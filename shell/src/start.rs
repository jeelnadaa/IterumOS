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

/// A file with its sign, its name and when it was open.
fn recent(f: &gtk::RecentInfo, done: &Rc<dyn Fn()>) -> gtk::Button {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let kind = f.mime_type();
    let sign = match kind.split('/').next().unwrap_or("") {
        "image" => "image-x-generic-symbolic",
        "audio" => "audio-x-generic-symbolic",
        "video" => "video-x-generic-symbolic",
        _ => "text-x-generic-symbolic",
    };
    let image = gtk::Image::builder().icon_name(sign).pixel_size(21).build();
    image.add_css_class("sign");
    row.append(&image);
    let name = f.display_name();
    let short = name.rsplit_once('.').filter(|_| !kind.starts_with("image/")).map_or(name.as_str(), |(n, _)| n);
    let title = gtk::Label::builder().label(short).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
    title.add_css_class("hit");
    row.append(&title);
    let when = gtk::Label::new(Some(&ago(f.visited().to_unix())));
    when.add_css_class("muted");
    when.add_css_class("small");
    row.append(&when);
    let b = gtk::Button::builder().child(&row).build();
    b.add_css_class("app");
    b.add_css_class("recent");
    b.set_hexpand(false);
    b.update_property(&[Property::Label(&f.display_name())]);
    let (d, uri) = (done.clone(), f.uri());
    b.connect_clicked(move |_| {
        d();
        if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE) {
            eprintln!("{uri}: {e}");
        }
    });
    b
}

/// How long ago, in few words.
pub fn ago(when: i64) -> String {
    let now = glib::DateTime::now_local();
    let then = glib::DateTime::from_unix_local(when);
    let (Ok(now), Ok(then)) = (now, then) else { return String::new() };
    let minutes = (now.to_unix() - when).max(0) / 60;
    let days = i64::from(now.day_of_year() - then.day_of_year()) + 365 * i64::from(now.year() - then.year());
    let day = |f: &str| then.format(f).map(String::from).unwrap_or_default();
    match (minutes, days) {
        (0, _) => tr("now"),
        (1..60, _) => format!("{minutes} {}", tr("min ago")),
        (_, 0) => format!("{} {}", minutes / 60, tr("h ago")),
        (_, 1) => tr("Yesterday"),
        (_, 2..7) => day("%A"),
        _ => day("%d %b"),
    }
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
                        // Selecting would let the next letter replace the ones already typed.
                        if let Some(text) = e.delegate().and_then(|d| d.downcast::<gtk::Text>().ok()).filter(|t| !t.has_focus()) {
                            text.grab_focus_without_selecting();
                        }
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

    pub fn is_open(&self) -> bool {
        self.menu.is_open() || self.grid.is_open()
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
        self.sheet.set_size_request(
            set.width as i32,
            match set.style {
                // As high as what is in it.
                StartStyle::Panel | StartStyle::Board | StartStyle::Index => -1,
                _ => set.height as i32,
            },
        );
        self.menu.set_place(if set.style == StartStyle::Board { Place::Upper } else { Place::Start });
        crate::panel::mark(&self.sheet, "board", set.style == StartStyle::Board);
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
            StartStyle::Board => self.board(&apps, &set, &done),
            _ => self.home(&apps, &set, &done, &stack),
        };
        stack.add_named(&home, Some("home"));
        stack.set_visible_child_name("home");
        self.sheet.append(&stack);
        if set.style != StartStyle::Board {
            self.sheet.append(&self.foot(&done));
        }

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
        entry.connect_activate(move |e| {
            // Enter can come before the search for the last letters has begun.
            if r.looked_for() != e.text() {
                r.look_for(&e.text());
            }
            d();
            r.open_selected();
        });
        let d = done.clone();
        results.on_open(move || d());
        results.steer_from(&entry);
        let d = done;
        entry.connect_stop_search(move |e| if e.text().is_empty() { d() } else { e.set_text("") });
        self.menu.search_with(&entry);
        *self.entry.borrow_mut() = Some(entry);
    }

    /// Every program as a large icon on one sheet.
    fn board(&self, apps: &[DesktopAppInfo], set: &StartMenu, done: &Rc<dyn Fn()>) -> gtk::Widget {
        let grid = flow(set.columns);
        for a in apps {
            grid.insert(&app_button(a, 54, done), -1);
        }
        gtk::ScrolledWindow::builder()
            .child(&grid)
            .propagate_natural_height(true)
            .max_content_height(set.height as i32)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build()
            .upcast()
    }

    fn home(&self, apps: &[DesktopAppInfo], set: &StartMenu, done: &Rc<dyn Fn()>, stack: &gtk::Stack) -> gtk::Widget {
        let s = shell();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = heading(&tr("Pinned"));
        title.set_hexpand(true);
        head.append(&title);
        let more = gtk::Button::builder()
            .child(&{
                let l = gtk::Box::new(gtk::Orientation::Horizontal, 2);
                l.append(&gtk::Label::new(Some(&tr("All programs"))));
                l.append(&gtk::Image::builder().icon_name("go-next-symbolic").pixel_size(17).build());
                l
            })
            .build();
        more.update_property(&[Property::Label(&tr("All programs"))]);
        more.add_css_class("muted");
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
            grid.insert(&app_button(a, 46, done), -1);
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&grid)
            .propagate_natural_height(true)
            .max_content_height(set.height as i32 - 300)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        column.append(&scroll);
        if set.recent {
            let files = lately(4);
            if !files.is_empty() {
                column.append(&heading(&tr("Recent")));
                let list = flow(2);
                list.set_column_spacing(2);
                for f in &files {
                    list.insert(&recent(f, done), -1);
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
        let list = self.list(apps, done, 40);
        list.add_css_class("index");
        list.set_hexpand(true);
        line.append(&list);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 6);
        side.add_css_class("lately");
        side.set_width_request((set.width as i32 * 2 / 5).clamp(180, 320));
        // Long names of files are cut, so the names of programs have room.
        side.set_hexpand(false);
        side.set_margin_top(8);
        if set.recent {
            let files = lately(4);
            if !files.is_empty() {
                side.append(&quiet_heading(&tr("Lately")));
            }
            for f in &files {
                side.append(&recent(f, done));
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
        let user = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        let name = glib::real_name().to_string_lossy().into_owned();
        let name = if name.is_empty() || name == "Unknown" { glib::user_name().to_string_lossy().into_owned() } else { name };
        let first: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let face =
            gtk::Label::builder().label(&first).valign(gtk::Align::Center).accessible_role(gtk::AccessibleRole::Presentation).build();
        face.add_css_class("face");
        user.append(&face);
        user.append(&gtk::Label::new(Some(&name)));
        user.set_hexpand(true);
        foot.append(&user);
        let index = shell().live.get::<StartMenu>().style == StartStyle::Index;
        for (icon, words, action) in [
            ("system-lock-screen-symbolic", tr("Lock"), "lock"),
            ("system-shutdown-symbolic", if index { tr("Off") } else { tr("Power") }, "power-menu"),
        ] {
            let b = iterum_ui::controls::icon_button(icon, &words);
            b.add_css_class("flat");
            if index {
                // With room for it, the word is there too.
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                line.append(&gtk::Image::builder().icon_name(icon).pixel_size(18).build());
                line.append(&gtk::Label::new(Some(&words)));
                b.set_child(Some(&line));
            }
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
        self.grid.search_with(&entry);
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
