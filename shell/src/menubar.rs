// SPDX-License-Identifier: GPL-3.0-or-later
//! The bar at the top with the menus of the current program, as on a Mac.
//!
//! Programs that share their menus over D-Bus (GTK's `org.gtk.Menus`) show them
//! here. Every program gets its own name, Window and Help.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use iterum_components::{BarItem, Edge as Side, Hiding, MenuBar, Taskbar};
use iterum_ipc::State;
use iterum_schema::Choice;
use iterum_ui::tr;

use crate::desk::Guard;
use crate::panel::{self, Hider, Part, clear};
use crate::{bar, shell};

pub struct MenuBarWindow {
    window: gtk::Window,
    _guards: Vec<Guard>,
    _hider: Option<Rc<Hider>>,
}

impl Part for MenuBarWindow {
    fn window(&self) -> &gtk::Window {
        &self.window
    }
    fn close(&self) {
        self.window.destroy();
    }
    fn toggle(&self) {}
}

fn menu(items: &[(&str, &str)]) -> gio::Menu {
    let m = gio::Menu::new();
    for (name, action) in items {
        m.append(Some(&tr(name)), Some(&format!("bar.{action}")));
    }
    m
}

impl MenuBarWindow {
    pub fn new(app: &gtk::Application, monitor: &gdk::Monitor, set: &MenuBar) -> Self {
        let window = panel::surface(app, "menubar", Layer::Top);
        panel::stretch(&window);
        window.set_monitor(Some(monitor));
        for e in [Edge::Top, Edge::Left, Edge::Right] {
            window.set_anchor(e, true);
        }
        let height = set.height as i32;
        window.set_exclusive_zone(if set.autohide == Hiding::Never { height } else { 0 });
        window.set_default_size(-1, height);
        let left = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let right = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let whole = gtk::CenterBox::new();
        whole.add_css_class("menubar");
        whole.set_size_request(-1, height);
        whole.set_start_widget(Some(&left));
        whole.set_end_widget(Some(&right));
        window.set_child(Some(&whole));
        window.update_property(&[Property::Label(&tr("Menu bar"))]);
        actions(&window);

        let start = gtk::MenuButton::builder()
            .child(&bar::logo(17))
            .tooltip_text(tr("System"))
            .menu_model(&{
                let m = gio::Menu::new();
                m.append_section(None, &menu(&[("About this PC", "about"), ("Settings…", "settings")]));
                m.append_section(None, &menu(&[("Force quit…", "force-quit")]));
                m.append_section(None, &menu(&[("Sleep", "sleep"), ("Restart…", "restart"), ("Shut down…", "shut-down")]));
                m.append_section(None, &menu(&[("Lock", "lock"), ("Log out…", "log-out")]));
                m
            })
            .build();
        start.update_property(&[Property::Label(&tr("System"))]);
        left.append(&start);
        let menus = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        left.append(&menus);

        let mut guards = Vec::new();
        // The same pieces as in the taskbar, in the size of this bar.
        let like = Taskbar { clock: set.clock.clone(), date: String::new(), icon_size: 24, ..Taskbar::default() };
        let screen = monitor.connector().map(|c| c.to_string()).unwrap_or_default();
        for i in set.items.iter().filter(|i| **i != BarItem::Space) {
            if let Some(w) = bar::item(*i, &like, &screen, false, &window, &mut guards) {
                w.add_css_class(&format!("it-{}", i.as_str()));
                right.append(&w);
            }
        }
        let shown: RefCell<Option<String>> = RefCell::default();
        let update = {
            let (menus, window) = (menus.clone(), window.clone());
            move |s: &State| {
                let app = s.windows.iter().find(|w| Some(w.id) == s.focused).map(|w| w.app.clone()).unwrap_or_default();
                if shown.borrow().as_ref() == Some(&app) {
                    return;
                }
                program_menus(&menus, &window, &app);
                *shown.borrow_mut() = Some(app);
            }
        };
        update(&shell().desk.state());
        guards.push(shell().desk.on_state(update));
        window.present();
        let hider = (set.autohide != Hiding::Never).then(|| Hider::new(&window, Side::Top, height));
        if let Some(h) = &hider {
            h.show(false);
        }
        Self { window, _guards: guards, _hider: hider }
    }
}

fn add(to: &gtk::Box, name: &str, m: &impl IsA<gio::MenuModel>, bold: bool) {
    // Without an arrow, as in every menu bar.
    let b = gtk::MenuButton::builder().child(&gtk::Label::new(Some(name))).menu_model(m).build();
    b.update_property(&[Property::Label(name)]);
    if bold {
        b.add_css_class("program");
    }
    to.append(&b);
}

/// A menu with its parts. Each line has a name and the keys it presses.
type Usual = (&'static str, Vec<&'static [(&'static str, &'static str)]>);

/// Menus every program has. They press the shortcuts that nearly all programs know, so they work
/// also for programs that share no menus of their own. A terminal has other ones for the same.
fn usual(terminal: bool) -> [Usual; 4] {
    if terminal {
        return [
            ("File", vec![&[("New tab", "Ctrl+Shift+T"), ("New window", "Ctrl+Shift+N")], &[("Close tab", "Ctrl+Shift+W")]]),
            ("Edit", vec![&[("Copy", "Ctrl+Shift+C"), ("Paste", "Ctrl+Shift+V")], &[("Find…", "Ctrl+Shift+F")]]),
            ("View", vec![&[("Larger", "Ctrl+Plus"), ("Smaller", "Ctrl+Minus"), ("Normal size", "Ctrl+0")]]),
            ("Go", vec![&[("Next tab", "Ctrl+Page_Down"), ("Previous tab", "Ctrl+Page_Up")]]),
        ];
    }
    [
        ("File", vec![&[("New", "Ctrl+N"), ("Open…", "Ctrl+O")], &[("Save", "Ctrl+S"), ("Print…", "Ctrl+P")], &[("Close tab", "Ctrl+W")]]),
        (
            "Edit",
            vec![
                &[("Undo", "Ctrl+Z"), ("Redo", "Ctrl+Shift+Z")],
                &[("Cut", "Ctrl+X"), ("Copy", "Ctrl+C"), ("Paste", "Ctrl+V"), ("Select all", "Ctrl+A")],
                &[("Find…", "Ctrl+F")],
            ],
        ),
        ("View", vec![&[("Larger", "Ctrl+Plus"), ("Smaller", "Ctrl+Minus"), ("Normal size", "Ctrl+0")], &[("Reload", "F5")]]),
        ("Go", vec![&[("Back", "Alt+Left"), ("Forward", "Alt+Right"), ("Up", "Alt+Up"), ("Home", "Alt+Home")]]),
    ]
}

fn is_terminal(app: &str) -> bool {
    let a = app.to_lowercase();
    ["terminal", "foot", "alacritty", "kitty", "konsole", "wezterm", "ghostty", "xterm", "ptyxis", "console"].iter().any(|t| a.contains(t))
}

fn program_menus(to: &gtk::Box, window: &gtk::Window, app: &str) {
    clear(to);
    let s = shell();
    let name = if app.is_empty() { tr("Desktop") } else { s.apps.name(app) };
    let own = gio::Menu::new();
    if app.is_empty() {
        own.append_section(None, &menu(&[("Change the wallpaper…", "wallpaper"), ("Settings…", "settings")]));
        add(to, &name, &own, true);
        return;
    }
    own.append_section(None, &menu(&[("New window", "new-window")]));
    own.append_section(None, &menu(&[("Hide", "hide"), ("Hide others", "hide-others")]));
    own.append_section(None, &menu(&[("Quit", "quit")]));
    add(to, &name, &own, true);

    let place = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    to.append(&place);
    for (title, parts) in usual(is_terminal(app)) {
        let m = gio::Menu::new();
        for part in parts {
            let section = gio::Menu::new();
            for (name, keys) in part {
                let item = gio::MenuItem::new(Some(&tr(name)), None);
                item.set_action_and_target_value(Some("bar.press"), Some(&keys.to_variant()));
                section.append_item(&item);
            }
            m.append_section(None, &section);
        }
        add(&place, &tr(title), &m, false);
    }
    // GTK programs put their menus at a path made from their name. Then those are shown instead.
    if app.contains('.')
        && let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
    {
        let path = format!("/{}", app.replace('.', "/").replace('-', "_"));
        let model = gio::DBusMenuModel::get(&bus, Some(app), &format!("{path}/menus/menubar"));
        window.insert_action_group("app", Some(&gio::DBusActionGroup::get(&bus, Some(app), &path)));
        let fill = move |m: &gio::MenuModel| {
            if m.n_items() == 0 {
                return;
            }
            clear(&place);
            for i in 0..m.n_items() {
                let label = m
                    .item_attribute_value(i, gio::MENU_ATTRIBUTE_LABEL, None)
                    .and_then(|v| v.get::<String>())
                    .unwrap_or_default()
                    .replace('_', "");
                if let Some(sub) = m.item_link(i, gio::MENU_LINK_SUBMENU) {
                    add(&place, &label, &sub, false);
                }
            }
        };
        fill(model.upcast_ref());
        // The answer arrives a moment later.
        model.connect_items_changed(move |m, _, _, _| fill(m.upcast_ref()));
        // The model must live as long as the bar shows it.
        to.connect_unrealize(move |_| drop(model.clone()));
    }
    let w = gio::Menu::new();
    w.append_section(None, &menu(&[("Minimize", "minimize"), ("Zoom", "zoom"), ("Fullscreen", "fullscreen")]));
    w.append_section(None, &menu(&[("Left half", "left"), ("Right half", "right"), ("Center", "center")]));
    w.append_section(None, &menu(&[("Close", "close")]));
    add(to, &tr("Window"), &w, false);
    add(to, &tr("Help"), &menu(&[("IterumOS guide", "guide")]), false);
}

fn actions(window: &gtk::Window) {
    let group = gio::SimpleActionGroup::new();
    let add = |name: &str, f: fn()| {
        let a = gio::SimpleAction::new(name, None);
        a.connect_activate(move |_, _| f());
        group.add_action(&a);
    };
    fn act(action: &str) {
        shell().act(&iterum_ipc::Do { action: action.into(), ..Default::default() });
    }
    add("about", || shell().open_settings("about"));
    add("settings", || shell().open_settings(""));
    add("wallpaper", || shell().open_settings("wallpaper"));
    add("force-quit", || shell().apps.launch("org.iterum.TaskManager"));
    add("sleep", || act("sleep"));
    add("restart", || act("power-menu"));
    add("shut-down", || act("power-menu"));
    add("lock", || act("lock"));
    add("log-out", || act("log-out"));
    add("new-window", || {
        let s = shell();
        let app = {
            let st = s.desk.state();
            st.windows.iter().find(|w| Some(w.id) == st.focused).map(|w| w.app.clone())
        };
        if let Some(a) = app {
            s.apps.launch(&a);
        }
    });
    add("hide", || shell().desk.do_to("hide-app", ""));
    add("hide-others", || shell().desk.do_to("hide-others", ""));
    add("quit", || shell().desk.do_to("quit-app", ""));
    add("minimize", || shell().desk.do_to("minimize", ""));
    add("zoom", || shell().desk.do_to("maximize", ""));
    add("fullscreen", || shell().desk.do_to("fullscreen", ""));
    add("left", || shell().desk.do_to("snap", "0 0 0.5 1"));
    add("right", || shell().desk.do_to("snap", "0.5 0 0.5 1"));
    add("center", || shell().desk.do_to("center", ""));
    add("close", || shell().desk.do_to("close", ""));
    add("guide", || shell().apps.launch("org.iterum.Guide"));
    let press = gio::SimpleAction::new("press", Some(gtk::glib::VariantTy::STRING));
    press.connect_activate(|_, v| {
        let Some(keys) = v.and_then(|v| v.get::<String>()) else { return };
        // The compositor waits until the menu is closed, so the keys arrive in the window.
        shell().desk.do_to("send-keys", &keys);
    });
    group.add_action(&press);
    window.insert_action_group("bar", Some(&group));
}
