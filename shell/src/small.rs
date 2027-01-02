// SPDX-License-Identifier: GPL-3.0-or-later
//! The smaller menus: run, power, window menu, clipboard, emoji, snap layouts,
//! screens, the level display, and the first start.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::Action;
use iterum_ipc::Do;
use iterum_schema::Value;
use iterum_system::turn::{self, Turn};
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
        let mut c = iterum_ui::alone::command("gio");
        c.arg("open").arg(if is_link { line.into() } else { path });
        c
    } else {
        let mut c = iterum_ui::alone::command("sh");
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
            Action::WindowMenu => self.window_menu(d.window, &d.to),
            Action::DesktopMenu => self.desktop_menu(&d.to),
            Action::SystemMenu => self.system_menu(),
            Action::ClipboardHistory => self.clipboard(),
            Action::EmojiPicker => self.emoji(),
            Action::SnapLayouts => self.layouts(d.window, &d.to),
            Action::DisplayMode => self.screens(),
            Action::Customize => crate::edit::toggle(&d.to),
            Action::Shortcuts => crate::cheat::toggle(),
            Action::NextLook => next_look(),
            Action::KurokoListen => crate::kuroko::listen(&d.to),
            Action::Kuroko => crate::kuroko::toggle(),
            Action::LookInside => crate::inside::toggle(),
            Action::PlainLook => crate::safe::css_is_off(),
            Action::TypeText => type_text(&d.to),
            Action::Tour => crate::tour::start(),
            Action::ScreenKeyboard => crate::keys::toggle(),
            Action::ScreenReader => crate::reader::toggle(),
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
            ("system-reboot-symbolic", tr("Restart"), || turn(Turn::Restart)),
            ("system-shutdown-symbolic", tr("Shut down"), || turn(Turn::Off)),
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

    /// Something is going on that must not be cut short.
    fn ask_to_turn(&self, what: Turn, busy: &[turn::Busy]) {
        let s = sheet(420);
        let off = what == Turn::Off;
        s.append(&heading(&if off { tr("Not finished yet") } else { tr("Restart later?") }));
        let why: Vec<String> = busy.iter().map(|b| format!("{}: {}.", b.who, tr(&b.why).trim_end_matches('.'))).collect();
        let text = tr("If the PC stops now, programs may be left half changed.");
        let words = gtk::Label::builder().label(format!("{}\n{text}", why.join("\n"))).wrap(true).xalign(0.0).build();
        words.add_css_class("muted");
        s.append(&words);
        let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
        let list: [(String, Option<&str>); 3] = [
            (if off { tr("Shut down when it is done") } else { tr("Restart when it is done") }, Some("--when-done")),
            (if off { tr("Shut down anyway") } else { tr("Restart anyway") }, Some("--anyway")),
            (tr("Stay on"), None),
        ];
        let mut first = None;
        for (name, how) in list {
            let b = gtk::Button::with_label(&name);
            if how == Some("--when-done") {
                b.add_css_class("suggested-action");
            }
            b.connect_clicked(move |_| {
                if let Some(m) = shell().small.open.borrow().as_ref() {
                    m.close();
                }
                if let Some(how) = how {
                    turn_now(what, how);
                }
            });
            buttons.append(&b);
            first.get_or_insert(b);
        }
        s.append(&buttons);
        self.show("turn", Place::Middle, &s);
        if let Some(b) = first {
            b.grab_focus();
        }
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

    /// A right click on the empty desktop.
    fn desktop_menu(&self, at: &str) {
        let s = sheet(250);
        s.set_spacing(2);
        let items: [(&str, String, fn()); 5] = [
            ("applications-graphics-symbolic", tr("Change the desktop"), || crate::edit::toggle("")),
            ("preferences-desktop-wallpaper-symbolic", tr("Wallpaper"), || shell().open_settings("wallpaper")),
            ("utilities-terminal-symbolic", tr("Terminal"), || shell().apps.launch("org.iterum.Terminal")),
            ("system-file-manager-symbolic", tr("Files"), || shell().apps.launch("org.iterum.Files")),
            ("emblem-system-symbolic", tr("Settings"), || shell().open_settings("")),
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
        self.show("desktop", Place::at(at, Place::Middle), &s);
        if let Some(b) = first {
            b.grab_focus();
        }
    }

    fn window_menu(&self, id: Option<u64>, at: &str) {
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
        // The look of only this program (SPEC section 6.2).
        let b =
            gtk::Button::builder().child(&gtk::Label::builder().label(tr("Change the look of this program…")).xalign(0.0).build()).build();
        b.add_css_class("flat");
        let app = s.apps.find(&w.app).and_then(|a| a.id()).map_or(w.app.clone(), |i| i.trim_end_matches(".desktop").to_string());
        b.connect_clicked(move |_| {
            let open = shell().small.open.borrow().clone();
            if let Some(m) = open {
                m.close();
            }
            shell().open_settings_for(&app);
        });
        page.append(&b);
        self.show("window", Place::at(at, Place::Middle), &page);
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
        // GTK brings a complete picker with search, but only one that opens beside something. So it
        // opens below the upper edge of our panel, which is as large, and leaves the background to it.
        let (width, height) = (560, 436);
        let s = gtk::Box::new(gtk::Orientation::Vertical, 0);
        s.add_css_class("sheet");
        s.add_css_class("emoji-sheet");
        s.set_size_request(width, height);
        let e = gtk::EmojiChooser::new();
        e.set_has_arrow(false);
        e.set_size_request(width, height);
        e.set_position(gtk::PositionType::Bottom);
        e.set_pointing_to(Some(&gtk::gdk::Rectangle::new(0, 0, width, 1)));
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
        // It can only hang from a window that is on the screen.
        let window = m.window.clone();
        window.add_tick_callback(move |w, _| {
            if !w.is_mapped() || w.width() == 0 {
                return glib::ControlFlow::Continue;
            }
            e.popup();
            glib::ControlFlow::Break
        });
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
        // One that is switched off is there to be switched on again.
        let mut list = s.desk.state().screens.clone();
        list.extend(s.desk.state().screens_off.iter().cloned());
        list.sort_by_key(|x| (!x.name.starts_with("eDP"), x.name.clone()));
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
            .spacing(8)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .hexpand(true)
            .build();
        let whole = gtk::Overlay::new();
        whole.add_css_class("first");
        whole.set_child(Some(&page));
        page.append(&crate::bar::logo(54));
        let title = gtk::Label::builder().label(tr("How should your desktop feel?")).margin_top(10).build();
        title.add_css_class("question");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        page.append(&title);
        let words = gtk::Label::new(Some(&tr("All three do the same. You can change it at any time.")));
        words.add_css_class("words");
        page.append(&words);
        let row = gtk::Box::builder().spacing(24).halign(gtk::Align::Center).homogeneous(true).margin_top(28).margin_bottom(22).build();
        // Three cards beside each other need 1086. On a small screen they get smaller.
        let wide = crate::panel::monitor(&shell().desk.active_screen()).map_or(1440, |m| m.geometry().width());
        let inside = ((wide - 48 - 60) / 3 - 28).clamp(150, 302);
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
                // It asks what somebody is used to, so the keys are meant too.
                let set = |key: &str| iterum_config::Change {
                    component: "theme".into(),
                    key: key.into(),
                    value: Some(Value::Text(theme.into())),
                };
                if let Err(e) = s.live.apply("Design", &[set("base"), set("shortcuts")]) {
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
                } else if theme != "tiling" {
                    // The new design needs a moment to stand there.
                    glib::timeout_add_local_once(std::time::Duration::from_millis(1500), crate::tour::offer);
                }
            })
        };
        let mut cards: Vec<gtk::Button> = Vec::new();
        for (theme, name, help) in [
            // Names of products stay as they are.
            ("windows", "Windows".into(), tr("A taskbar and a start menu")),
            ("mac", tr("Mac"), tr("A menu bar and a Dock")),
            ("iterum", tr("IterumOS"), tr("One bar, and colours from your picture")),
        ] {
            let c = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let picture = iterum_ui::mini::mini(&shell().live, theme, (inside, inside * 5 / 8), 18.0);
            picture.set_margin_bottom(12);
            c.append(&picture);
            for (text, class) in [(&name, "card-name"), (&help, "card-help")] {
                let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
                l.add_css_class(class);
                c.append(&l);
            }
            let b = gtk::Button::builder().child(&c).build();
            b.add_css_class("card-of-three");
            b.add_css_class(&format!("nr{}", cards.len()));
            b.update_property(&[Property::Label(&name), Property::Description(&help)]);
            let f = choose.clone();
            b.connect_clicked(move |_| f(theme));
            row.append(&b);
            cards.push(b);
        }
        page.append(&row);
        // Whoever knows one set of shortcuts can keep it with any design.
        let keys = gtk::Box::builder().spacing(14).halign(gtk::Align::Center).build();
        let words = gtk::Label::new(Some(&tr("Shortcuts")));
        words.add_css_class("near");
        keys.append(&words);
        keys.append(&iterum_ui::mini::shortcuts(&shell().live));
        page.append(&keys);
        let more = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).valign(gtk::Align::End).margin_bottom(26).build();
        for (theme, words) in [("tiling", tr("I already use Linux")), ("windows", tr("Skip"))] {
            let b = gtk::Button::with_label(&words);
            b.add_css_class("flat");
            b.add_css_class("near");
            let f = choose.clone();
            let skip = theme == "windows";
            b.connect_clicked(move |_| {
                f(theme);
                if skip {
                    // Who skips the question doesn't want a tour either.
                    crate::tour::forget();
                }
                if theme == "tiling" {
                    from_hyprland();
                }
            });
            more.append(&b);
        }
        whole.add_overlay(&more);
        *self.open.borrow_mut() = Some(m.clone());
        m.open();
        // The focus only stays once the window is there.
        if let Some(b) = cards.into_iter().next() {
            glib::idle_add_local_once(move || {
                b.grab_focus();
            });
        }
    }
}

/// Brings over the config of someone who used Hyprland before, and says what became of it.
fn from_hyprland() {
    let config = glib::user_config_dir().join("hypr");
    if !["hyprland.lua", "hyprland.conf"].iter().any(|f| config.join(f).exists()) {
        return;
    }
    glib::spawn_future_local(async move {
        let run = || iterum_ui::alone::command("iterumctl").arg("import-hyprland").output();
        let Ok(Ok(o)) = gtk::gio::spawn_blocking(run).await else { return };
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        let (title, text) = if o.status.success() {
            (
                tr("Your Hyprland config is here too"),
                format!(
                    "{} iterumctl import-hyprland --try",
                    said.lines().next().unwrap_or("").replace("(listed above)", &tr("shown by:")).trim_end_matches('.')
                ),
            )
        } else {
            (tr("Your Hyprland config couldn't be read"), String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("").to_string())
        };
        let _ = iterum_ui::alone::command("notify-send").args(["-i", "preferences-system", &title, &text]).spawn();
    });
}

/// Types a text. It goes through the clipboard, which works for every letter and in every program, and what was in there
/// before comes back.
fn type_text(text: &str) {
    thread_local! {
        /// What was in the clipboard before the first of several texts, and how many were typed since the start.
        static BEFORE: std::cell::RefCell<(Option<String>, u32)> = const { std::cell::RefCell::new((None, 0)) };
    }
    if text.is_empty() {
        return;
    }
    let text = text.to_string();
    glib::spawn_future_local(async move {
        let now = gio::spawn_blocking(clip::text).await.ok().flatten();
        // While one text waits to be read, the clipboard holds that one, and not what the person had copied.
        let mine = BEFORE.with_borrow_mut(|(old, n)| {
            *n += 1;
            if old.is_none() {
                *old = now;
            }
            *n
        });
        shell().clip.once_new(paste);
        clip::copy_text(&text);
        // The program reads it when the keys arrive.
        glib::timeout_future(std::time::Duration::from_millis(600)).await;
        let old = BEFORE.with_borrow_mut(|(old, n)| if *n == mine { old.take() } else { None });
        if let Some(old) = old.filter(|o| *o != text) {
            clip::copy_text(&old);
        }
    });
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

/// Switches the PC off or restarts it. During an update it asks first.
fn turn(what: Turn) {
    glib::spawn_future_local(async move {
        let busy = gio::spawn_blocking(move || turn::busy(what)).await.unwrap_or_default();
        if busy.is_empty() {
            turn_now(what, "");
        } else {
            shell().small.ask_to_turn(what, &busy);
        }
    });
}

fn turn_now(what: Turn, how: &str) {
    let mut c = iterum_ui::alone::command("iterumctl");
    c.args(["turn", if what == Turn::Restart { "restart" } else { "off" }]);
    if !how.is_empty() {
        c.arg(how);
    }
    apps::spawn(c);
}

pub fn log_out() {
    let mut c = iterum_ui::alone::command("loginctl");
    c.args(["terminate-session", &std::env::var("XDG_SESSION_ID").unwrap_or_default()]);
    apps::spawn(c);
}

/// Goes through the looks that the user kept.
fn next_look() {
    let live = &shell().live;
    let Some(name) = live.with(iterum_config::Config::next_look) else {
        shell().notes.say(
            "dialog-information",
            &tr("You have kept no look yet"),
            &tr("Settings, Look, My looks keeps the one you see now."),
            &[],
            |_| {},
        );
        return;
    };
    if let Err(e) = live.change(|c| c.use_look(&name)) {
        eprintln!("The look {name} can't be used: {e}");
    }
}
