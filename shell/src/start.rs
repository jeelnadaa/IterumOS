// SPDX-License-Identifier: GPL-3.0-or-later
//! The Start menu, and the full-screen grid of all programs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gio_unix::DesktopAppInfo;
use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::{StartMenu, StartStyle, Taskbar};
use iterum_ui::{Live, tr};

use crate::panel::{Menu, Place, clear, heading};
use crate::{search, shell};

pub struct Start {
    menu: Rc<Menu>,
    grid: Rc<Menu>,
    sheet: gtk::Box,
    all: gtk::Box,
    entry: RefCell<Option<gtk::SearchEntry>>,
    stale: Cell<bool>,
}

fn app_button(a: &DesktopAppInfo, size: i32, done: &Rc<dyn Fn()>) -> gtk::Button {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let image = gtk::Image::builder().pixel_size(size).build();
    match a.icon() {
        Some(i) => image.set_from_gicon(&i),
        None => image.set_icon_name(Some("application-x-executable")),
    }
    column.append(&image);
    column.append(
        &gtk::Label::builder()
            .label(a.name())
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(12)
            .lines(2)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .build(),
    );
    let b = gtk::Button::builder().child(&column).build();
    b.add_css_class("app");
    b.update_property(&[Property::Label(&a.name())]);
    let (app, done) = (a.clone(), done.clone());
    b.connect_clicked(move |_| {
        done();
        shell().apps.start(&app);
    });
    let click = gtk::GestureClick::builder().button(3).build();
    let id = a.id().map(|i| i.trim_end_matches(".desktop").to_string()).unwrap_or_default();
    click.connect_pressed(move |g, _, _, _| {
        if let Some(w) = g.widget() {
            crate::bar::task_menu(&w, &id, &[]);
        }
    });
    b.add_controller(click);
    b
}

fn app_row(a: &DesktopAppInfo, size: i32) -> gtk::ListBoxRow {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, size / 2);
    let image = gtk::Image::builder().pixel_size(size).build();
    match a.icon() {
        Some(i) => image.set_from_gicon(&i),
        None => image.set_icon_name(Some("application-x-executable")),
    }
    line.append(&image);
    line.append(&gtk::Label::builder().label(a.name()).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
    let row = gtk::ListBoxRow::builder().child(&line).build();
    row.update_property(&[Property::Label(&a.name())]);
    row
}

fn quiet_heading(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).margin_start(8).margin_top(10).build();
    l.add_css_class("muted");
    l
}

/// Files opened last that are still there, the newest first.
fn lately(most: usize) -> Vec<gtk::RecentInfo> {
    let mut all: Vec<gtk::RecentInfo> =
        gtk::RecentManager::default().items().into_iter().filter(|i| i.is_local() && !i.is_private_hint() && i.exists()).collect();
    all.sort_by_key(|i| std::cmp::Reverse(i.visited().to_unix()));
    all.truncate(most);
    all
}

fn flow(columns: u32) -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .max_children_per_line(columns)
        .min_children_per_line(columns)
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .valign(gtk::Align::Start)
        .build()
}

impl Start {
    pub fn new(app: &gtk::Application, _: &Live) -> Rc<Self> {
        let sheet = gtk::Box::new(gtk::Orientation::Vertical, 14);
        sheet.add_css_class("sheet");
        let menu = Menu::new(app, "start", Place::Start, &sheet);
        menu.window.update_property(&[Property::Label(&tr("Start menu"))]);
        let all = gtk::Box::new(gtk::Orientation::Vertical, 24);
        all.add_css_class("grid");
        let grid = Menu::new(app, "grid", Place::Full, &all);
        grid.window.update_property(&[Property::Label(&tr("All programs"))]);
        let me = Rc::new(Self { menu, grid, sheet, all, entry: RefCell::default(), stale: Cell::new(true) });
        let weak = Rc::downgrade(&me);
        me.menu.on_open(move || {
            if let Some(m) = weak.upgrade() {
                m.fill_if_stale();
                let entry = m.entry.borrow().clone();
                if let Some(e) = entry {
                    e.set_text("");
                    e.grab_focus();
                    // If the menu was just filled, GTK still wants to move the focus
                    // away from the text box that is gone, so this has the last word.
                    glib::idle_add_local_once(move || {
                        e.grab_focus();
                    });
                }
            }
        });
        me
    }

    /// Makes everything ready in advance, so the menu opens at once.
    pub fn warm_up(self: &Rc<Self>) {
        let me = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || me.fill_if_stale());
    }

    pub fn rebuild(&self) {
        self.stale.set(true);
    }

    pub fn toggle(self: &Rc<Self>, grid: bool) {
        let whole = grid || shell().live.get::<StartMenu>().style == StartStyle::Grid;
        if whole {
            if !self.grid.is_open() {
                self.fill_grid();
            }
            self.grid.toggle();
        } else {
            self.menu.toggle();
        }
    }

    fn done(self: &Rc<Self>) -> Rc<dyn Fn()> {
        let me = Rc::downgrade(self);
        Rc::new(move || {
            if let Some(m) = me.upgrade() {
                m.menu.close();
                m.grid.close();
                // The order by use may have changed. Done now, so the next time opens at once.
                m.stale.set(true);
                glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                    if !m.menu.is_open() {
                        m.fill_if_stale();
                    }
                });
            }
        })
    }

    fn fill_if_stale(self: &Rc<Self>) {
        if self.stale.replace(false) {
            self.fill();
        }
    }

    fn fill(self: &Rc<Self>) {
        let s = shell();
        let set = s.live.get::<StartMenu>();
        clear(&self.sheet);
        let index = set.style == StartStyle::Index;
        crate::panel::mark(&self.sheet, "index-sheet", index);
        // The index is as high as the screen; the window decides.
        self.sheet.set_size_request(set.width as i32, if index { -1 } else { set.height as i32 });
        let entry = gtk::SearchEntry::builder()
            .placeholder_text(if index { tr("Open or find") } else { tr("Search for programs, settings and files") })
            .build();
        entry.add_css_class("find");
        entry.update_property(&[Property::Label(&tr("Search"))]);
        self.sheet.append(&entry);

        let stack =
            gtk::Stack::builder().vexpand(true).transition_type(gtk::StackTransitionType::SlideLeftRight).transition_duration(160).build();
        let results = search::Results::new();
        stack.add_named(&results.widget, Some("search"));
        let done = self.done();
        let apps = s.apps.all();
        let home = match set.style {
            StartStyle::List => self.list(&apps, &done, 24),
            StartStyle::Index => self.index(&apps, &set, &done),
            _ => self.home(&apps, &set, &done, &stack),
        };
        stack.add_named(&home, Some("home"));
        stack.set_visible_child_name("home");
        self.sheet.append(&stack);
        self.sheet.append(&self.foot(&done));

        let (st, r) = (stack.clone(), results.clone());
        entry.connect_search_changed(move |e| {
            let text = e.text();
            if text.trim().is_empty() {
                st.set_visible_child_name("home");
            } else {
                r.look_for(&text);
                st.set_visible_child_name("search");
            }
        });
        let (r, d) = (results.clone(), done.clone());
        entry.connect_activate(move |_| {
            d();
            r.open_selected();
        });
        let d = done.clone();
        results.on_open(move || d());
        results.steer_from(&entry);
        let d = done;
        entry.connect_stop_search(move |e| if e.text().is_empty() { d() } else { e.set_text("") });
        *self.entry.borrow_mut() = Some(entry);
    }

    fn home(&self, apps: &[DesktopAppInfo], set: &StartMenu, done: &Rc<dyn Fn()>, stack: &gtk::Stack) -> gtk::Widget {
        let s = shell();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = heading(&tr("Pinned"));
        title.set_hexpand(true);
        head.append(&title);
        let more = gtk::Button::with_label(&tr("All programs"));
        more.add_css_class("flat");
        head.append(&more);
        column.append(&head);
        let pins = if set.pins.is_empty() { s.live.get::<Taskbar>().pins } else { set.pins.clone() };
        let mut shown: Vec<DesktopAppInfo> = pins.iter().filter_map(|p| s.apps.find(p)).collect();
        // With only a few pins, the most common programs fill the space.
        for a in apps {
            if shown.len() >= (set.columns * 3) as usize {
                break;
            }
            if !shown.iter().any(|x| x.id() == a.id()) && set.pins.is_empty() {
                shown.push(a.clone());
            }
        }
        let grid = flow(set.columns);
        for a in &shown {
            grid.insert(&app_button(a, 40, done), -1);
        }
        let scroll = gtk::ScrolledWindow::builder().child(&grid).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        column.append(&scroll);
        if set.recent {
            let mut used: Vec<&DesktopAppInfo> = apps.iter().filter(|a| a.id().is_some_and(|i| s.apps.uses(&i) > 0)).collect();
            used.sort_by_key(|a| std::cmp::Reverse(a.id().map_or(0, |i| s.apps.uses(&i))));
            if !used.is_empty() {
                column.append(&heading(&tr("Used most")));
                let list = flow(2);
                for a in used.into_iter().take(4) {
                    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    line.append(
                        &gtk::Image::builder()
                            .gicon(&a.icon().unwrap_or_else(|| gio::ThemedIcon::new("application-x-executable").upcast()))
                            .pixel_size(28)
                            .build(),
                    );
                    line.append(&gtk::Label::builder().label(a.name()).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
                    let b = gtk::Button::builder().child(&line).build();
                    b.add_css_class("app");
                    b.update_property(&[Property::Label(&a.name())]);
                    let (a, d) = (a.clone(), done.clone());
                    b.connect_clicked(move |_| {
                        d();
                        shell().apps.start(&a);
                    });
                    list.insert(&b, -1);
                }
                column.append(&list);
            }
        }
        // The list of all programs is behind a button, as in Windows.
        let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = heading(&tr("All programs"));
        title.set_hexpand(true);
        head.append(&title);
        let back = gtk::Button::with_label(&tr("Back"));
        back.add_css_class("flat");
        head.append(&back);
        page.append(&head);
        page.append(&self.list(apps, done, 24));
        stack.add_named(&page, Some("all"));
        let st = stack.clone();
        more.connect_clicked(move |_| st.set_visible_child_name("all"));
        let st = stack.clone();
        back.connect_clicked(move |_| st.set_visible_child_name("home"));
        column.upcast()
    }

    /// Every program by name in large letters. Beside them what was used lately, and what plays.
    fn index(&self, apps: &[DesktopAppInfo], set: &StartMenu, done: &Rc<dyn Fn()>) -> gtk::Widget {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 26);
        let list = self.list(apps, done, 38);
        list.add_css_class("index");
        list.set_hexpand(true);
        line.append(&list);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 6);
        side.add_css_class("lately");
        side.set_width_request((set.width as i32 * 2 / 5).clamp(180, 320));
        side.set_margin_top(8);
        if set.recent {
            let files = lately(5);
            if !files.is_empty() {
                side.append(&quiet_heading(&tr("Lately")));
            }
            for f in files {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                let image = match f.gicon() {
                    Some(i) => gtk::Image::from_gicon(&i),
                    None => gtk::Image::from_icon_name("text-x-generic"),
                };
                image.set_pixel_size(22);
                row.append(&image);
                row.append(
                    &gtk::Label::builder()
                        .label(f.display_name())
                        .xalign(0.0)
                        .hexpand(true)
                        .ellipsize(pango::EllipsizeMode::Middle)
                        .build(),
                );
                let b = gtk::Button::builder().child(&row).build();
                b.update_property(&[Property::Label(&f.display_name())]);
                let (d, uri) = (done.clone(), f.uri());
                b.connect_clicked(move |_| {
                    d();
                    if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE) {
                        eprintln!("{uri}: {e}");
                    }
                });
                side.append(&b);
            }
        }
        if let Some(m) = shell().status.now().music {
            side.append(&quiet_heading(&tr("Playing")));
            side.append(&crate::quick::music(&m.title, &m.artist, m.playing));
        }
        // Without anything to show, the programs get the whole width.
        side.set_visible(side.first_child().is_some());
        line.append(&side);
        line.upcast()
    }

    fn list(&self, apps: &[DesktopAppInfo], done: &Rc<dyn Fn()>, size: i32) -> gtk::Widget {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).activate_on_single_click(true).build();
        list.update_property(&[Property::Label(&tr("All programs"))]);
        for a in apps {
            list.append(&app_row(a, size));
        }
        let names: Vec<String> = apps.iter().map(|a| a.name().to_uppercase()).collect();
        // Large names are easy to find without letters between them.
        if size < 30 {
            list.set_header_func(move |row, before| {
                let letter = |r: &gtk::ListBoxRow| {
                    names.get(r.index() as usize).and_then(|n| n.chars().next()).map(|c| if c.is_alphabetic() { c } else { '#' })
                };
                if before.is_none_or(|b| letter(b) != letter(row)) {
                    let l = heading(&letter(row).map(String::from).unwrap_or_default());
                    l.add_css_class("muted");
                    l.set_margin_start(10);
                    l.set_margin_top(6);
                    row.set_header(Some(&l));
                } else {
                    row.set_header(gtk::Widget::NONE);
                }
            });
        }
        let (all, d) = (apps.to_vec(), done.clone());
        list.connect_row_activated(move |_, r| {
            if let Some(a) = all.get(r.index() as usize) {
                d();
                shell().apps.start(a);
            }
        });
        gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build().upcast()
    }

    fn foot(&self, done: &Rc<dyn Fn()>) -> gtk::Widget {
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        foot.add_css_class("foot");
        let user = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        user.append(&gtk::Image::builder().icon_name("avatar-default-symbolic").pixel_size(22).build());
        let name = glib::real_name().to_string_lossy().into_owned();
        let name = if name.is_empty() || name == "Unknown" { glib::user_name().to_string_lossy().into_owned() } else { name };
        user.append(&gtk::Label::new(Some(&name)));
        user.set_hexpand(true);
        foot.append(&user);
        for (icon, words, action) in
            [("emblem-system-symbolic", tr("Settings"), "settings"), ("system-shutdown-symbolic", tr("Power"), "power-menu")]
        {
            let b = iterum_ui::controls::icon_button(icon, &words);
            let d = done.clone();
            b.connect_clicked(move |_| {
                d();
                shell().act(&iterum_ipc::Do { action: action.into(), ..Default::default() });
            });
            foot.append(&b);
        }
        foot.upcast()
    }

    fn fill_grid(self: &Rc<Self>) {
        clear(&self.all);
        let s = shell();
        let apps = s.apps.all();
        let entry = gtk::SearchEntry::builder().placeholder_text(tr("Search")).halign(gtk::Align::Center).width_chars(34).build();
        entry.add_css_class("find");
        entry.update_property(&[Property::Label(&tr("Search"))]);
        let grid = flow(7);
        grid.set_halign(gtk::Align::Center);
        let done = self.done();
        for a in &apps {
            grid.insert(&app_button(a, 72, &done), -1);
        }
        let names: Vec<String> =
            apps.iter().map(|a| format!("{} {}", a.name(), a.generic_name().unwrap_or_default()).to_lowercase()).collect();
        let e = entry.clone();
        grid.set_filter_func(move |c| {
            let wanted = e.text().to_lowercase();
            names.get(c.index() as usize).is_some_and(|n| n.contains(wanted.trim()))
        });
        let g = grid.clone();
        entry.connect_search_changed(move |_| g.invalidate_filter());
        let g = grid.clone();
        entry.connect_activate(move |_| {
            // Enter opens the first one that is left.
            let mut child = g.first_child();
            while let Some(c) = child {
                if c.is_child_visible() && c.is_mapped() {
                    if let Some(b) = c.first_child().and_downcast::<gtk::Button>() {
                        b.emit_clicked();
                    }
                    break;
                }
                child = c.next_sibling();
            }
        });
        let weak = Rc::downgrade(self);
        entry.connect_stop_search(move |_| {
            if let Some(m) = weak.upgrade() {
                m.grid.close();
            }
        });
        self.all.append(&entry);
        let scroll = gtk::ScrolledWindow::builder().child(&grid).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        self.all.append(&scroll);
        entry.grab_focus();
        // A click beside the programs closes it.
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |g, _, x, y| {
            let hit = g.widget().and_then(|w| w.pick(x, y, gtk::PickFlags::DEFAULT));
            let empty =
                hit.is_none_or(|h| h.ancestor(gtk::Button::static_type()).is_none() && !h.is::<gtk::Text>() && !h.is::<gtk::Button>());
            if let Some(m) = weak.upgrade().filter(|_| empty) {
                m.grid.close();
            }
        });
        scroll.add_controller(click);
    }
}
