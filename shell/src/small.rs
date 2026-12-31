// SPDX-License-Identifier: GPL-3.0-or-later
//! The smaller menus: run, power, window menu, clipboard, emoji, snap layouts,
//! screens, the level display, and the first start.

use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{glib, pango, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::Action;
use iterum_ipc::Do;
use iterum_schema::Value;
use iterum_ui::tr;

use crate::clip::{self, Copied};
use crate::panel::{self, Menu, Place, heading};
use crate::{apps, shell};

pub struct Small {
    app: gtk::Application,
    level: gtk::Window,
    level_icon: gtk::Image,
    level_bar: gtk::ProgressBar,
    level_round: Rc<Cell<u32>>,
    /// The menu that is open now. Only one at a time.
    open: RefCell<Option<Rc<Menu>>>,
}

type Job = Box<dyn Fn()>;

/// Runs a line the way the Run box and search do.
pub fn run_line(line: &str) {
    let line = line.trim();
    let is_link = line.starts_with("http://") || line.starts_with("https://");
    let path = if let Some(r) = line.strip_prefix("~/") { glib::home_dir().join(r) } else { std::path::PathBuf::from(line) };
    let mut c = if is_link || (line.starts_with(['/', '~']) && path.exists() && (path.is_dir() || !is_program(&path))) {
        let mut c = Command::new("gio");
        c.arg("open").arg(if is_link { line.into() } else { path });
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", line]);
        c
    };
    c.current_dir(glib::home_dir());
    apps::spawn(c);
}

fn is_program(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn sheet(width: i32) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    b.add_css_class("sheet");
    b.set_size_request(width, -1);
    b
}

fn row_button(icon: &str, words: &str) -> gtk::Button {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    line.append(&gtk::Image::builder().icon_name(icon).pixel_size(18).build());
    line.append(&gtk::Label::builder().label(words).xalign(0.0).build());
    let b = gtk::Button::builder().child(&line).build();
    b.add_css_class("flat");
    b.update_property(&[Property::Label(words)]);
    b
}

impl Small {
    pub fn new(app: &gtk::Application) -> Self {
        let level = panel::surface(app, "level", Layer::Overlay);
        level.set_keyboard_mode(KeyboardMode::None);
        level.set_anchor(Edge::Bottom, true);
        level.set_margin(Edge::Bottom, 48);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        line.add_css_class("sheet");
        line.add_css_class("level");
        let level_icon = gtk::Image::builder().pixel_size(20).build();
        let level_bar = gtk::ProgressBar::builder().valign(gtk::Align::Center).build();
        line.append(&level_icon);
        line.append(&level_bar);
        level.set_child(Some(&line));
        Self { app: app.clone(), level, level_icon, level_bar, level_round: Rc::default(), open: RefCell::default() }
    }

    /// The small display that appears when volume or brightness change.
    pub fn show_level(&self, icon: &str, percent: u32) {
        self.level_icon.set_icon_name(Some(icon));
        self.level_bar.set_fraction(f64::from(percent.min(100)) / 100.0);
        self.level.set_monitor(panel::monitor(&shell().desk.active_screen()).as_ref());
        self.level.present();
        let round = self.level_round.get() + 1;
        self.level_round.set(round);
        let (r, w) = (self.level_round.clone(), self.level.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || {
            if r.get() == round {
                w.set_visible(false);
            }
        });
    }

    fn show(&self, name: &str, place: Place, child: &impl IsA<gtk::Widget>) -> Rc<Menu> {
        let m = Menu::new(&self.app, name, place, child);
        if name == "suggest" {
            // Nobody asked for it, so it must not take the keyboard: the next letter belongs to the window.
            m.window.set_keyboard_mode(KeyboardMode::None);
        }
        if let Some(old) = self.open.borrow_mut().replace(m.clone()) {
            old.close();
            old.window.destroy();
        }
        m.open();
        m
    }

    /// The same key again closes the menu instead of opening it anew.
    fn closes(&self, name: &str) -> bool {
        let open = self.open.borrow().clone();
        match open {
            Some(m) if m.is_open() && m.window.has_css_class(&format!("layer-menu-{name}")) => {
                m.close();
                true
            }
            _ => false,
        }
    }

    pub fn act(&self, action: Action, d: &Do) {
        match action {
            Action::RunDialog => self.run_box(),
            Action::PowerMenu | Action::LogOut => self.power(),
            Action::WindowMenu => self.window_menu(d.window),
            Action::SystemMenu => self.system_menu(),
            Action::ClipboardHistory => self.clipboard(),
            Action::EmojiPicker => self.emoji(),
            Action::SnapLayouts => self.layouts(d.window, &d.to),
            Action::DisplayMode => self.screens(),
            Action::Customize => self.customize(),
            _ => eprintln!("{} isn't something the shell does", d.action),
        }
    }

    fn run_box(&self) {
        if self.closes("run") {
            return;
        }
        let s = sheet(440);
        s.append(&heading(&tr("Run")));
        let words = gtk::Label::builder().label(tr("Type a program, folder, file or web address.")).xalign(0.0).build();
        words.add_css_class("muted");
        s.append(&words);
        let entry = gtk::Entry::new();
        entry.update_property(&[Property::Label(&tr("What to run"))]);
        s.append(&entry);
        let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        let ok = gtk::Button::with_label(&tr("Run"));
        ok.add_css_class("suggested-action");
        buttons.append(&ok);
        s.append(&buttons);
        let m = self.show("run", Place::Start, &s);
        let (e, menu) = (entry.clone(), Rc::downgrade(&m));
        let go = move || {
            let line = e.text();
            if !line.trim().is_empty() {
                if let Some(m) = menu.upgrade() {
                    m.close();
                }
                run_line(&line);
            }
        };
        let g = Rc::new(go);
        let g2 = g.clone();
        entry.connect_activate(move |_| g());
        ok.connect_clicked(move |_| g2());
        entry.grab_focus();
    }

    fn power(&self) {
        if self.closes("power") {
            return;
        }
        let s = sheet(260);
        let list: [(&str, String, fn()); 5] = [
            ("system-lock-screen-symbolic", tr("Lock"), || shell().desk.do_to("lock", "")),
            ("weather-clear-night-symbolic", tr("Sleep"), || shell().desk.do_to("sleep", "")),
            ("system-log-out-symbolic", tr("Log out"), log_out),
            ("system-reboot-symbolic", tr("Restart"), || systemctl("reboot")),
            ("system-shutdown-symbolic", tr("Shut down"), || systemctl("poweroff")),
        ];
        let buttons: Vec<gtk::Button> = list
            .into_iter()
            .map(|(icon, words, f)| {
                let b = row_button(icon, &words);
                b.connect_clicked(move |_| {
                    if let Some(m) = shell().small.open.borrow().as_ref() {
                        m.close();
                    }
                    f();
                });
                s.append(&b);
                b
            })
            .collect();
        self.show("power", Place::Middle, &s);
        buttons[0].grab_focus();
    }

    fn system_menu(&self) {
        if self.closes("system") {
            return;
        }
        let s = sheet(280);
        s.set_spacing(2);
        let items: [(&str, String, fn()); 7] = [
            ("emblem-system-symbolic", tr("Settings"), || shell().open_settings("")),
            ("computer-symbolic", tr("About this PC"), || shell().open_settings("about")),
            ("utilities-system-monitor-symbolic", tr("Task manager"), || shell().apps.launch("org.iterum.TaskManager")),
            ("utilities-terminal-symbolic", tr("Terminal"), || shell().apps.launch("org.iterum.Terminal")),
            ("system-file-manager-symbolic", tr("Files"), || shell().apps.launch("org.iterum.Files")),
            ("system-run-symbolic", tr("Run…"), || shell().small.act(Action::RunDialog, &Do::default())),
            ("system-shutdown-symbolic", tr("Shut down or log out…"), || shell().small.act(Action::PowerMenu, &Do::default())),
        ];
        let mut first = None;
        for (icon, words, f) in items {
            let b = row_button(icon, &words);
            b.connect_clicked(move |_| {
                let open = shell().small.open.borrow().clone();
                if let Some(m) = open {
                    m.close();
                }
                f();
            });
            s.append(&b);
            first.get_or_insert(b);
        }
        self.show("system", Place::Start, &s);
        if let Some(b) = first {
            b.grab_focus();
        }
    }

    fn window_menu(&self, id: Option<u64>) {
        let s = shell();
        let id = id.or(s.desk.state().focused);
        let Some(w) = s.desk.state().windows.iter().find(|w| Some(w.id) == id).cloned() else { return };
        if self.closes("window") {
            return;
        }
        let page = sheet(280);
        page.set_spacing(2);
        let title = gtk::Label::builder()
            .label(&w.title)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(30)
            .margin_bottom(6)
            .build();
        title.add_css_class("muted");
        page.append(&title);
        let screens = s.desk.state().screens.len();
        let desktops = s.desk.state().desktops.len();
        let mut items: Vec<(String, &str, String)> = vec![
            (if w.maximized { tr("Restore") } else { tr("Maximize") }, "maximize", String::new()),
            (tr("Minimize"), "minimize", String::new()),
            (if w.fullscreen { tr("Leave fullscreen") } else { tr("Fullscreen") }, "fullscreen", String::new()),
            (if w.always_on_top { tr("No longer on top") } else { tr("Always on top") }, "always-on-top", String::new()),
            (if w.all_desktops { tr("Only on this desktop") } else { tr("Show on all desktops") }, "all-desktops", String::new()),
        ];
        if desktops > 1 {
            items.push((
                tr("Move to the next desktop"),
                "move-to-desktop",
                if (w.desktop as usize) < desktops { (w.desktop + 1).to_string() } else { "1".into() },
            ));
        }
        if screens > 1 {
            items.push((tr("Move to the next screen"), "move-to-screen", "next".into()));
        }
        items.push((tr("Close"), "close", String::new()));
        for (words, action, to) in items {
            let b = gtk::Button::builder().child(&gtk::Label::builder().label(&words).xalign(0.0).build()).build();
            b.add_css_class("flat");
            b.connect_clicked(move |_| {
                let open = shell().small.open.borrow().clone();
                if let Some(m) = open {
                    m.close();
                }
                shell().desk.act(Do { action: action.into(), to: to.clone(), window: id, ..Do::default() });
            });
            page.append(&b);
        }
        self.show("window", Place::Middle, &page);
    }

    // -- clipboard

    fn clipboard(&self) {
        if self.closes("clipboard") {
            return;
        }
        let s = sheet(380);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = heading(&tr("Clipboard"));
        title.set_hexpand(true);
        head.append(&title);
        let empty = gtk::Button::with_label(&tr("Clear all"));
        empty.add_css_class("flat");
        head.append(&empty);
        s.append(&head);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).activate_on_single_click(true).build();
        list.update_property(&[Property::Label(&tr("Copied things"))]);
        let all = shell().clip.all.borrow().clone();
        for c in &all {
            let w: gtk::Widget = match c {
                Copied::Text(t) => {
                    let short: String = t.trim().chars().take(300).collect();
                    gtk::Label::builder()
                        .label(&short)
                        .xalign(0.0)
                        .wrap(true)
                        .wrap_mode(pango::WrapMode::WordChar)
                        .lines(3)
                        .ellipsize(pango::EllipsizeMode::End)
                        .build()
                        .upcast()
                }
                Copied::Picture(t, _) => gtk::Picture::builder()
                    .paintable(t)
                    .content_fit(gtk::ContentFit::Contain)
                    .height_request(90)
                    .halign(gtk::Align::Start)
                    .build()
                    .upcast(),
            };
            list.append(&w);
        }
        if all.is_empty() {
            let l = gtk::Label::new(Some(&tr("What you copy appears here. It is forgotten when you log out.")));
            l.set_wrap(true);
            l.add_css_class("muted");
            s.append(&l);
        }
        s.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .max_content_height(460)
                .propagate_natural_height(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        );
        let m = self.show("clipboard", Place::End, &s);
        let menu = Rc::downgrade(&m);
        list.connect_row_activated(move |_, r| {
            if let Some(c) = all.get(r.index() as usize) {
                shell().clip.once_new(paste);
                clip::put(c);
                if let Some(m) = menu.upgrade() {
                    m.close();
                }
            }
        });
        let l = list.clone();
        empty.connect_clicked(move |_| {
            shell().clip.all.borrow_mut().clear();
            l.remove_all();
        });
        list.select_row(list.row_at_index(0).as_ref());
        if let Some(r) = list.row_at_index(0) {
            r.grab_focus();
        }
    }

    fn emoji(&self) {
        if self.closes("emoji") {
            return;
        }
        // GTK brings a complete picker with search. It hangs from an invisible box.
        let s = gtk::Box::new(gtk::Orientation::Vertical, 0);
        s.set_size_request(8, 8);
        let e = gtk::EmojiChooser::new();
        e.set_has_arrow(false);
        e.set_parent(&s);
        let m = self.show("emoji", Place::Middle, &s);
        m.sticky.set(true);
        let menu = Rc::downgrade(&m);
        e.connect_emoji_picked(move |_, text| {
            shell().clip.once_new(paste);
            clip::copy_text(text);
        });
        e.connect_closed(move |e| {
            let (e, menu) = (e.clone(), menu.clone());
            glib::idle_add_local_once(move || {
                e.unparent();
                if let Some(m) = menu.upgrade() {
                    m.close();
                }
            });
        });
        e.popup();
    }

    // -- arranging

    fn layouts(&self, id: Option<u64>, to: &str) {
        let s = shell();
        let Some(id) = id.or(s.desk.state().focused) else { return };
        if to == "suggest" {
            self.suggest(id);
            return;
        }
        if self.closes("layouts") {
            return;
        }
        let page = sheet(-1);
        page.append(&heading(&tr("Snap layouts")));
        let grid = gtk::Grid::builder().column_spacing(14).row_spacing(14).build();
        // Each layout is a list of parts: x, y, width and height as shares.
        let third = 1.0 / 3.0;
        let all: [&[(f64, f64, f64, f64)]; 6] = [
            &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 0.5, 1.0)],
            &[(0.0, 0.0, 0.65, 1.0), (0.65, 0.0, 0.35, 1.0)],
            &[(0.0, 0.0, third, 1.0), (third, 0.0, third, 1.0), (2.0 * third, 0.0, third, 1.0)],
            &[(0.0, 0.0, 0.5, 1.0), (0.5, 0.0, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)],
            &[(0.0, 0.0, 0.5, 0.5), (0.5, 0.0, 0.5, 0.5), (0.0, 0.5, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)],
            &[(0.0, 0.0, 0.25, 1.0), (0.25, 0.0, 0.5, 1.0), (0.75, 0.0, 0.25, 1.0)],
        ];
        let mut first = None;
        for (i, layout) in all.iter().enumerate() {
            let place = gtk::Fixed::new();
            place.set_size_request(132, 80);
            for (n, (x, y, w, h)) in layout.iter().enumerate() {
                let b = gtk::Button::builder().width_request((w * 132.0 - 4.0) as i32).height_request((h * 80.0 - 4.0) as i32).build();
                b.add_css_class("zone");
                b.update_property(&[Property::Label(&format!("{} {}, {} {}", tr("Layout"), i + 1, tr("part"), n + 1))]);
                let zone = format!("{x} {y} {w} {h}");
                b.connect_clicked(move |_| {
                    let open = shell().small.open.borrow().clone();
                    if let Some(m) = open {
                        m.close();
                    }
                    shell().desk.act(Do { action: "snap".into(), to: zone.clone(), window: Some(id), ..Do::default() });
                });
                place.put(&b, x * 132.0 + 2.0, y * 80.0 + 2.0);
                first.get_or_insert(b);
            }
            grid.attach(&place, i as i32 % 3, i as i32 / 3, 1, 1);
        }
        page.append(&grid);
        self.show("layouts", Place::Upper, &page);
        if let Some(b) = first {
            b.grab_focus();
        }
    }

    /// After a window snapped to one half: offers the others for the empty half.
    fn suggest(&self, id: u64) {
        let s = shell();
        // This arrives before the news that the window moved, so ask.
        let state = s.desk.fresh();
        let Some(w) = state.windows.iter().find(|w| w.id == id && w.snapped).cloned() else { return };
        let Some(screen) = state.screens.iter().find(|x| x.name == w.screen).cloned() else { return };
        let (x, y, width, height) = screen.usable;
        let near = |a: i32, b: i32| (a - b).abs() < 24;
        // Only when a clean half is left.
        let (zone, left) = if near(w.width, width / 2) && near(w.height, height) {
            if near(w.x, x) { ("0.5 0 0.5 1", x + width / 2) } else { ("0 0 0.5 1", x) }
        } else {
            return;
        };
        let taken = state.windows.iter().any(|o| o.id != id && o.snapped && o.visible && near(o.x, left));
        let others: Vec<_> = state.windows.iter().rev().filter(|o| o.id != id && o.visible && !o.fullscreen).cloned().collect();
        if others.is_empty() || taken {
            return;
        }
        let page = sheet(-1);
        page.set_valign(gtk::Align::Center);
        page.append(&heading(&tr("Choose a window for this side")));
        let list =
            gtk::FlowBox::builder().max_children_per_line(2).min_children_per_line(1).selection_mode(gtk::SelectionMode::None).build();
        for o in others.iter().take(6) {
            let c = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).width_request(190).height_request(120).build();
            picture.set_paintable(s.desk.picture(iterum_ipc::Target::Window(o.id), 380, 240).as_ref());
            c.append(&picture);
            c.append(&gtk::Label::builder().label(&o.title).ellipsize(pango::EllipsizeMode::End).max_width_chars(20).build());
            let b = gtk::Button::builder().child(&c).build();
            b.add_css_class("app");
            b.update_property(&[Property::Label(&o.title)]);
            let other = o.id;
            b.connect_clicked(move |_| {
                let open = shell().small.open.borrow().clone();
                if let Some(m) = open {
                    m.close();
                }
                shell().desk.act(Do { action: "snap".into(), to: zone.into(), window: Some(other), ..Do::default() });
                shell().desk.do_on("focus", other);
            });
            list.insert(&b, -1);
        }
        page.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .propagate_natural_height(true)
                .propagate_natural_width(true)
                .max_content_height(height * 3 / 4)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        );
        let _ = y;
        let m = self.show("suggest", Place::Middle, &page);
        // It goes by itself, or as soon as something else happens to the windows.
        let menu = Rc::downgrade(&m);
        glib::timeout_add_local_once(std::time::Duration::from_secs(8), move || {
            if let Some(m) = menu.upgrade() {
                m.close();
            }
        });
        let (menu, guard) = (Rc::downgrade(&m), Rc::new(RefCell::new(None)));
        let g = guard.clone();
        *guard.borrow_mut() = Some(s.desk.on_state(move |now| {
            let still = now.focused == Some(id) && now.windows.iter().any(|w| w.id == id && w.snapped);
            if !still {
                if let Some(m) = menu.upgrade() {
                    m.close();
                }
                // Not here: this list is being walked through right now.
                let g = g.clone();
                glib::idle_add_local_once(move || drop(g.take()));
            }
        }));
        // In the middle of the empty half.
        m.window.set_anchor(Edge::Left, true);
        m.window.set_margin(Edge::Left, left - screen.x + (width / 2 - 440).max(20) / 2);
    }

    fn screens(&self) {
        if self.closes("screens") {
            return;
        }
        let s = shell();
        let list = s.desk.state().screens.clone();
        let page = sheet(300);
        page.append(&heading(&tr("Screens")));
        if list.len() < 2 {
            let l = gtk::Label::builder().label(tr("Only one screen is connected.")).xalign(0.0).build();
            page.append(&l);
        } else {
            let (one, two) = (list[0].name.clone(), list[1].name.clone());
            let set = |changes: Vec<(String, Vec<(&'static str, Value)>)>| {
                move || {
                    let s = shell();
                    let Value::Records(mut all) = s.live.value("screens", "screen") else { return };
                    for (name, values) in &changes {
                        let i = all.iter().position(|r| r.get("name") == Some(&Value::Text(name.clone()))).unwrap_or_else(|| {
                            all.push([("name".to_string(), Value::Text(name.clone()))].into());
                            all.len() - 1
                        });
                        for (k, v) in values {
                            all[i].insert((*k).into(), v.clone());
                        }
                    }
                    if let Err(e) = s.live.set("screens", "screen", Some(Value::Records(all))) {
                        eprintln!("{e}");
                    }
                }
            };
            let (on, off, none) = (Value::Bool(true), Value::Bool(false), Value::Text(String::new()));
            let modes: Vec<(&str, String, Job)> = vec![
                (
                    "video-single-display-symbolic",
                    format!("{} {one}", tr("Only")),
                    Box::new(set(vec![(one.clone(), vec![("enabled", on.clone())]), (two.clone(), vec![("enabled", off.clone())])])),
                ),
                (
                    "view-mirror-symbolic",
                    tr("The same on both"),
                    Box::new(set(vec![
                        (one.clone(), vec![("enabled", on.clone())]),
                        (two.clone(), vec![("enabled", on.clone()), ("mirror", Value::Text(one.clone()))]),
                    ])),
                ),
                (
                    "video-joined-displays-symbolic",
                    tr("One large desktop"),
                    Box::new(set(vec![
                        (one.clone(), vec![("enabled", on.clone())]),
                        (two.clone(), vec![("enabled", on.clone()), ("mirror", none)]),
                    ])),
                ),
                (
                    "video-single-display-symbolic",
                    format!("{} {two}", tr("Only")),
                    Box::new(set(vec![(two, vec![("enabled", on)]), (one, vec![("enabled", off)])])),
                ),
            ];
            for (icon, words, f) in modes {
                let b = row_button(icon, &words);
                b.connect_clicked(move |_| {
                    let open = shell().small.open.borrow().clone();
                    if let Some(m) = open {
                        m.close();
                    }
                    f();
                });
                page.append(&b);
            }
        }
        self.show("screens", Place::End, &page);
    }

    /// Choose a part of the desktop and change it.
    fn customize(&self) {
        if self.closes("customize") {
            return;
        }
        let page = sheet(360);
        page.set_spacing(4);
        page.append(&heading(&tr("What do you want to change?")));
        let s = shell();
        let taskbar = s.live.get::<iterum_components::Taskbar>().enabled;
        let list: Vec<(&str, String, &str)> = vec![
            ("preferences-desktop-theme-symbolic", tr("Colours, fonts and style"), "theme"),
            ("preferences-desktop-wallpaper-symbolic", tr("Wallpaper"), "wallpaper"),
            ("view-app-grid-symbolic", if taskbar { tr("Taskbar") } else { tr("Dock") }, if taskbar { "taskbar" } else { "dock" }),
            ("open-menu-symbolic", tr("Start menu"), "start-menu"),
            ("focus-windows-symbolic", tr("Window switcher"), "switcher"),
            ("window-symbolic", tr("Windows and title bars"), "windows"),
            ("view-dual-symbolic", tr("Automatic layouts"), "tiling"),
            ("media-playback-start-symbolic", tr("Animations"), "animations"),
            ("input-keyboard-symbolic", tr("Shortcuts"), "shortcuts"),
        ];
        for (icon, words, target) in list {
            let b = row_button(icon, &words);
            b.connect_clicked(move |_| {
                let open = shell().small.open.borrow().clone();
                if let Some(m) = open {
                    m.close();
                }
                shell().open_settings(target);
            });
            page.append(&b);
        }
        self.show("customize", Place::Middle, &page);
    }

    // -- first start

    /// On the USB stick: try it, or install it.
    fn offer_install(&self) {
        let page = sheet(460);
        page.append(&heading(&tr("Try IterumOS, or install it?")));
        let words = gtk::Label::builder()
            .label(tr("You can try everything first. Nothing on this PC changes, and \"Install IterumOS\" is always in the Start menu."))
            .wrap(true)
            .xalign(0.0)
            .build();
        words.add_css_class("muted");
        page.append(&words);
        let row = gtk::Box::builder().spacing(10).homogeneous(true).margin_top(6).build();
        let (try_it, install) = (gtk::Button::with_label(&tr("Try it")), gtk::Button::with_label(&tr("Install")));
        install.add_css_class("suggested-action");
        for (b, start) in [(&try_it, false), (&install, true)] {
            b.connect_clicked(move |_| {
                let open = shell().small.open.borrow().clone();
                if let Some(m) = open {
                    m.close();
                }
                if start {
                    shell().apps.launch("org.iterum.Installer");
                }
            });
            row.append(b);
        }
        page.append(&row);
        self.show("install", Place::Middle, &page);
        glib::idle_add_local_once(move || {
            try_it.grab_focus();
        });
    }

    pub fn first_start(&self) {
        let mark = apps::state_dir().join("iterum/welcomed");
        if mark.exists() || std::env::var_os("ITERUM_NO_WELCOME").is_some() {
            return;
        }
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(20)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.add_css_class("overview");
        page.set_vexpand(true);
        page.set_hexpand(true);
        whole.append(&page);
        let title = gtk::Label::new(Some(&tr("How should your desktop feel?")));
        title.add_css_class("title");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        page.append(&title);
        let words = gtk::Label::new(Some(&tr("All three can do the same. You can change it at any time.")));
        words.add_css_class("muted");
        page.append(&words);
        let row = gtk::Box::builder().spacing(20).halign(gtk::Align::Center).homogeneous(true).build();
        let m = Menu::new(&self.app, "welcome", Place::Full, &whole);
        m.sticky.set(true);
        m.window.set_keyboard_mode(KeyboardMode::Exclusive);
        // Above the taskbar, which would only distract now.
        m.window.set_layer(Layer::Overlay);
        m.window.update_property(&[Property::Label(&tr("Welcome"))]);
        let choose = {
            let menu = Rc::downgrade(&m);
            Rc::new(move |theme: &'static str| {
                let s = shell();
                if let Err(e) = s.live.set("theme", "base", Some(Value::Text(theme.into()))) {
                    eprintln!("{e}");
                }
                let mark = apps::state_dir().join("iterum/welcomed");
                let _ = std::fs::create_dir_all(mark.parent().unwrap_or(&mark));
                let _ = std::fs::write(&mark, theme);
                if let Some(m) = menu.upgrade() {
                    m.close();
                }
                if std::path::Path::new("/run/archiso").exists() {
                    shell().small.offer_install();
                }
            })
        };
        let mut first = None;
        for (theme, name, help) in [
            ("windows", tr("Windows"), tr("A taskbar and a start menu")),
            ("mac", tr("Mac"), tr("A menu bar and a Dock")),
            ("iterum", tr("IterumOS"), tr("One bar, and colours from your picture")),
        ] {
            let c = gtk::Box::new(gtk::Orientation::Vertical, 10);
            c.append(&sketch(theme));
            let n = gtk::Label::new(Some(&name));
            n.add_css_class("heading");
            c.append(&n);
            let h = gtk::Label::new(Some(&help));
            h.add_css_class("muted");
            c.append(&h);
            let b = gtk::Button::builder().child(&c).build();
            b.add_css_class("choice");
            b.update_property(&[Property::Label(&name), Property::Description(&help)]);
            let f = choose.clone();
            b.connect_clicked(move |_| f(theme));
            row.append(&b);
            first.get_or_insert(b);
        }
        page.append(&row);
        // Whoever knows one set of shortcuts can keep it with any design.
        let keys = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        let words = gtk::Label::new(Some(&tr("Shortcuts")));
        words.add_css_class("muted");
        keys.append(&words);
        let group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        group.add_css_class("linked");
        let mut lead: Option<gtk::ToggleButton> = None;
        for (value, name) in [("", tr("As the desktop")), ("windows", tr("Windows")), ("mac", tr("macOS")), ("iterum", tr("IterumOS"))] {
            let b = gtk::ToggleButton::builder().label(&name).active(value.is_empty()).build();
            b.update_property(&[Property::Label(&format!("{}: {name}", tr("Shortcuts")))]);
            b.set_group(lead.as_ref());
            lead.get_or_insert_with(|| b.clone());
            b.connect_toggled(move |b| {
                if b.is_active()
                    && let Err(e) = shell().live.set("theme", "shortcuts", Some(Value::Text(value.into())))
                {
                    eprintln!("{e}");
                }
            });
            group.append(&b);
        }
        keys.append(&group);
        page.append(&keys);
        let more = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).build();
        for (theme, words) in [("tiling", tr("I already use Linux")), ("windows", tr("Skip"))] {
            let b = gtk::Button::with_label(&words);
            b.add_css_class("flat");
            let f = choose.clone();
            b.connect_clicked(move |_| f(theme));
            more.append(&b);
        }
        page.append(&more);
        *self.open.borrow_mut() = Some(m.clone());
        m.open();
        // The focus only stays once the window is there.
        if let Some(b) = first {
            glib::idle_add_local_once(move || {
                b.grab_focus();
            });
        }
    }
}

/// A small picture of a desktop style, on its own wallpaper.
fn sketch(theme: &'static str) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(288).content_height(180).build();
    let dark = iterum_ui::theme::is_dark(&shell().live.get());
    let picture = match theme {
        "mac" => "evening",
        "iterum" => "cello",
        _ => "silk",
    };
    let wall = iterum_components::Wallpaper { picture: picture.into(), ..Default::default() };
    let palette = iterum_components::palette::palette(&wall, dark, |_| None);
    let photo =
        iterum_components::palette::file(&wall, dark).and_then(|f| gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(f, 576, 360, false).ok());
    a.set_draw_func(move |_, cx, w, h| {
        use gtk::gdk::prelude::GdkCairoContextExt;
        let (w, h) = (f64::from(w), f64::from(h));
        // Drawn on a desktop of 160 by 100.
        let u = w / 160.0;
        let round = |x: f64, y: f64, w: f64, h: f64, r: f64| {
            use std::f64::consts::PI;
            let (x, y, w, h, r) = (x * u, y * u, w * u, h * u, r * u);
            cx.new_sub_path();
            cx.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
            cx.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
            cx.arc(x + r, y + h - r, r, PI / 2.0, PI);
            cx.arc(x + r, y + r, r, PI, 1.5 * PI);
            cx.close_path();
        };
        let ink = |color: &str, alpha: f64| {
            let c = iterum_schema::parse_color(color).unwrap_or([0.5; 4]);
            cx.set_source_rgba(f64::from(c[0]), f64::from(c[1]), f64::from(c[2]), alpha);
        };
        let fill = |color: &str, alpha: f64| {
            ink(color, alpha);
            let _ = cx.fill();
        };
        round(0.0, 0.0, 160.0, h / u, 6.0);
        cx.clip();
        if let Some(p) = &photo {
            let _ = cx.save();
            cx.scale(w / f64::from(p.width()), h / f64::from(p.height()));
            cx.set_source_pixbuf(p, 0.0, 0.0);
            let _ = cx.paint();
            let _ = cx.restore();
        }
        let (panel, icon) = if dark { ("#1B2028", "#E9EEF5") } else { ("#FFFFFF", "#8A97A6") };
        let sheet = |x: f64, y: f64, w: f64, h: f64| {
            round(x, y, w, h, if theme == "mac" { 6.0 } else { 3.0 });
            if theme == "iterum" { fill(&palette.surface, 1.0) } else { fill(panel, 0.85) }
        };
        sheet(26.0, 20.0, 78.0, 50.0);
        sheet(54.0, 32.0, 80.0, 50.0);
        match theme {
            "mac" => {
                for (i, c) in ["#FF5F57", "#FEBC2E", "#28C840"].into_iter().enumerate() {
                    round(59.0 + 6.0 * i as f64, 36.0, 3.6, 3.6, 1.8);
                    fill(c, 1.0);
                }
                round(0.0, 0.0, 160.0, 7.0, 0.0);
                fill(panel, 0.85);
                round(44.0, 86.0, 72.0, 11.0, 4.0);
                fill(panel, 0.85);
                for i in 0..6 {
                    round(49.0 + 11.0 * f64::from(i), 88.0, 7.0, 7.0, 2.0);
                    fill(if i == 0 { &palette.accent } else { icon }, 1.0);
                }
            }
            "iterum" => {
                // The frame, with the picture inside.
                cx.rectangle(0.0, 0.0, w, h);
                cx.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
                round(10.0, 2.0, 148.0, h / u - 4.0, 4.0);
                fill(&palette.frame, 1.0);
                round(12.0, 5.0, 1.4, 60.0, 0.7);
                fill(&palette.frame_text, 0.45);
                round(12.0, 5.0, 1.4, 30.0, 0.7);
                fill(&palette.accent, 1.0);
                for i in 0..7 {
                    round(2.6, 6.0 + 8.0 * i as f64, 5.0, 5.0, 1.2);
                    fill(&palette.icons[i % 4], 1.0);
                }
                round(54.0, 32.0, 80.0, 50.0, 3.0);
                ink(&palette.accent, 1.0);
                cx.set_line_width(1.4 * u);
                let _ = cx.stroke();
            }
            _ => {
                round(6.0, 87.0, 148.0, 10.0, 4.0);
                fill(panel, 0.85);
                for i in 0..7 {
                    round(54.0 + 8.0 * f64::from(i), 89.5, 5.0, 5.0, 1.4);
                    fill(if i == 0 { &palette.accent } else { icon }, 1.0);
                }
            }
        }
    });
    a
}

/// Pastes into the program that had the keyboard before the menu opened.
fn paste() {
    let s = shell();
    let app = {
        let st = s.desk.state();
        st.windows.iter().find(|w| Some(w.id) == st.focused).map(|w| w.app.to_lowercase()).unwrap_or_default()
    };
    let terminal = ["terminal", "foot", "kitty", "alacritty", "konsole"].iter().any(|t| app.contains(t));
    s.desk.do_to("send-keys", if terminal { "Ctrl+Shift+V" } else { "Ctrl+V" });
}

fn systemctl(what: &str) {
    let mut c = Command::new("systemctl");
    c.arg(what);
    apps::spawn(c);
}

fn log_out() {
    let mut c = Command::new("loginctl");
    c.args(["terminate-session", &std::env::var("XDG_SESSION_ID").unwrap_or_default()]);
    apps::spawn(c);
}
