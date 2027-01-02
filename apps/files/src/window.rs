// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows with tabs, the bar with the path, the menus and everything they do.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_components::{FileManager, FilesView};
use iterum_schema::{Choice, Value};
use iterum_ui::controls::icon_button;
use iterum_ui::fold::{Fold, Room};
use iterum_ui::{Live, tr};

use crate::ops::{self, Job, Report, Taken, Undo};
use crate::pane::{Host, Pane};
use crate::{archive, ask, clip, item, jobs, places, preview};

const KEYS: [(&str, &[&str]); 31] = [
    ("win.back", &["<Alt>Left", "BackSpace"]),
    ("win.forward", &["<Alt>Right"]),
    ("win.up", &["<Alt>Up"]),
    ("win.home", &["<Alt>Home"]),
    ("win.reload", &["F5", "<Ctrl>r"]),
    ("win.path", &["<Ctrl>l", "F4"]),
    ("win.search", &["<Ctrl>f", "F3"]),
    ("win.new-tab", &["<Ctrl>t"]),
    ("win.close-tab", &["<Ctrl>w"]),
    ("win.new-window", &["<Ctrl>n"]),
    ("win.next-tab", &["<Ctrl>Tab", "<Ctrl>Page_Down"]),
    ("win.previous-tab", &["<Ctrl><Shift>Tab", "<Ctrl>Page_Up"]),
    ("win.copy", &["<Ctrl>c", "<Ctrl>Insert"]),
    ("win.cut", &["<Ctrl>x"]),
    ("win.paste", &["<Ctrl>v", "<Shift>Insert"]),
    ("win.undo", &["<Ctrl>z"]),
    ("win.select-all", &["<Ctrl>a"]),
    ("win.rename", &["F2"]),
    ("win.trash", &["Delete"]),
    ("win.delete", &["<Shift>Delete"]),
    ("win.new-folder", &["<Ctrl><Shift>n"]),
    ("win.properties", &["<Alt>Return"]),
    ("win.open", &["<Alt>Down"]),
    ("win.open-tab", &["<Ctrl>Return"]),
    ("win.hidden", &["<Ctrl>h"]),
    ("win.preview", &["F9", "<Alt>p"]),
    ("win.view::details", &["<Ctrl>1", "<Ctrl><Shift>6"]),
    ("win.view::icons", &["<Ctrl>2", "<Ctrl><Shift>2"]),
    ("win.view::columns", &["<Ctrl>3"]),
    ("win.bigger", &["<Ctrl>plus", "<Ctrl>equal"]),
    ("win.smaller", &["<Ctrl>minus"]),
];

/// These keys belong to a text box while one is used.
const TEXT_KEYS: [&str; 9] =
    ["win.back", "win.copy", "win.cut", "win.paste", "win.undo", "win.select-all", "win.trash", "win.delete", "win.open"];

const CSS: &str = "
columnview.files, listview.files, gridview.icons { background: transparent; }
columnview.files > listview > row { padding: 0; border-radius: 6px; }
columnview.files cell { padding: 5px 8px; }
scrolledwindow:focus-visible { outline: none; }
listview.files > row { padding: 5px 10px; border-radius: 6px; margin: 1px 6px; }
gridview.icons { padding: 3px 11px 11px; }
gridview.icons > child { padding: 12px 8px 10px; margin: 3px; border-radius: 11px; transition: background 200ms; }
gridview.icons > child:hover { background: @it_lift; }
gridview.icons > child:selected { background: alpha(@it_accent, 0.26); }
gridview.icons image { transition: -gtk-icon-transform 400ms cubic-bezier(0.2, 1.3, 0.4, 1); }
gridview.icons > child:hover image { -gtk-icon-transform: translateY(-4px) scale(1.05); }
gridview.icons > child:active image { -gtk-icon-transform: scale(0.95); }
.tile-name { font-size: 13px; font-weight: 500; }
.tile-below { font-size: 12px; }
.info { padding: 4px 16px 14px 6px; }
.info .shot { padding: 0 16px; }
.info .name { font-size: 16px; font-weight: 600; }
.info .facts { font-size: 12.5px; }
.info .paper-text { font-size: 8.5px; padding: 14px 0; }
.info menubutton label, .info button label { font-size: 13px; }
";

pub fn prepare(app: &gtk::Application) {
    let p = gtk::CssProvider::new();
    p.load_from_string(CSS);
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    for (action, keys) in KEYS {
        app.set_accels_for_action(action, keys);
    }
}

struct Tab {
    pane: Rc<Pane>,
    page: gtk::Widget,
    title: gtk::Label,
    back: RefCell<Vec<gio::File>>,
    forward: RefCell<Vec<gio::File>>,
}

pub struct Window {
    window: gtk::ApplicationWindow,
    live: Live,
    tabs: gtk::Notebook,
    all: RefCell<Vec<Rc<Tab>>>,
    path: gtk::Box,
    path_stack: gtk::Stack,
    path_text: gtk::Entry,
    search: gtk::SearchEntry,
    places: RefCell<Option<Rc<places::Places>>>,
    side: gtk::Box,
    preview: gtk::Box,
    preview_box: gtk::Revealer,
    status: gtk::Label,
    /// What is chosen, how full the drive is, and what is free.
    picked: gtk::Label,
    full: gtk::ProgressBar,
    free: gtk::Label,
    trash_bar: gtk::Box,
    jobs: jobs::Jobs,
    space: Cell<u32>,
    room: Cell<Room>,
}

pub fn open(app: &gtk::Application, live: &Live, folder: &gio::File, choose: Vec<gio::File>) {
    let w = Window::new(app, live);
    w.add_tab(folder);
    if let Some(t) = w.tab().filter(|_| !choose.is_empty()) {
        t.pane.choose(choose);
    }
    w.window.present();
}

fn section(m: &gio::Menu, items: &[(&str, &str)]) {
    let s = gio::Menu::new();
    for (name, action) in items {
        s.append(Some(&tr(name)), Some(&format!("win.{action}")));
    }
    m.append_section(None, &s);
}

/// Without places at the side, the top row is where a Mac's buttons lie.
fn mark_first(top: &gtk::WindowHandle, first: bool) {
    if first { top.add_css_class("first") } else { top.remove_css_class("first") }
}

impl Window {
    fn new(app: &gtk::Application, live: &Live) -> Rc<Self> {
        let set: FileManager = live.get();
        let bar = gtk::Box::builder().spacing(12).valign(gtk::Align::Center).build();
        let pair = gtk::Box::builder().valign(gtk::Align::Center).build();
        pair.add_css_class("pair");
        bar.append(&pair);
        let [_, forward] = [("go-previous-symbolic", tr("Back"), "win.back"), ("go-next-symbolic", tr("Forward"), "win.forward")].map(
            |(icon, name, action)| {
                let b = icon_button(icon, &name);
                b.add_css_class("flat");
                b.set_action_name(Some(action));
                pair.append(&b);
                b
            },
        );
        let path = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
        path.add_css_class("pathbar");
        path.update_property(&[Property::Label(&tr("Where you are"))]);
        let path_scroll = gtk::ScrolledWindow::builder()
            .child(&path)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::External)
            .hexpand(true)
            .propagate_natural_width(true)
            .build();
        // The end of the path matters most.
        path_scroll.hadjustment().connect_changed(|a| a.set_value(a.upper()));
        let path_text = gtk::Entry::builder().hexpand(true).build();
        path_text.update_property(&[Property::Label(&tr("Type where to go"))]);
        let path_stack = gtk::Stack::builder().hexpand(true).build();
        path_stack.add_named(&path_scroll, Some("buttons"));
        path_stack.add_named(&path_text, Some("text"));
        bar.append(&path_stack);
        let search = gtk::SearchEntry::builder()
            .placeholder_text(tr("Search"))
            .width_chars(5)
            .max_width_chars(17)
            .valign(gtk::Align::Center)
            .build();
        search.update_property(&[Property::Label(&tr("Search in this folder"))]);
        bar.append(&search);
        // With little room the box makes way for its sign.
        let look = icon_button("system-search-symbolic", &tr("Search in this folder"));
        look.add_css_class("flat");
        look.set_action_name(Some("win.search"));
        look.set_visible(false);
        bar.append(&look);
        let views = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        views.add_css_class("seg");
        views.set_valign(gtk::Align::Center);
        for (icon, name, view) in [
            ("view-list-symbolic", tr("List"), "details"),
            ("view-grid-symbolic", tr("Icons"), "icons"),
            ("view-column-symbolic", tr("Columns"), "columns"),
        ] {
            let b = gtk::ToggleButton::builder().icon_name(icon).tooltip_text(&name).build();
            b.add_css_class("sign");
            b.update_property(&[Property::Label(&name)]);
            b.set_action_name(Some("win.view"));
            b.set_action_target_value(Some(&view.to_variant()));
            views.append(&b);
        }
        bar.append(&views);
        let menu = gio::Menu::new();
        section(
            &menu,
            &[("New folder", "new-folder"), ("New text file", "new-file"), ("New tab", "new-tab"), ("New window", "new-window")],
        );
        section(&menu, &[("List", "view::details"), ("Icons", "view::icons"), ("Columns", "view::columns")]);
        section(&menu, &[("Paste", "paste"), ("Select all", "select-all"), ("Undo", "undo")]);
        section(
            &menu,
            &[("Show hidden files", "hidden"), ("Preview", "preview"), ("Larger icons", "bigger"), ("Smaller icons", "smaller")],
        );
        section(&menu, &[("Open in Terminal", "terminal"), ("Mark this folder", "mark"), ("Settings", "settings")]);
        let more = gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).tooltip_text(tr("Menu")).build();
        more.update_property(&[Property::Label(&tr("Menu"))]);
        more.add_css_class("flat");
        more.set_direction(gtk::ArrowType::Up);

        let tabs = gtk::Notebook::builder().scrollable(true).show_border(false).show_tabs(false).hexpand(true).build();
        let side = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.add_css_class("side");
        side.append(&iterum_ui::head::side_top());
        side.set_visible(set.sidebar);
        let panel = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).width_request(set.preview_width as i32).build();
        panel.set_hexpand(false);
        panel.add_css_class("info");
        let holder = gtk::ScrolledWindow::builder()
            .child(&panel)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::External)
            .build();
        let preview_box = gtk::Revealer::builder()
            .child(&holder)
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .transition_duration(140)
            .reveal_child(set.preview)
            .build();
        let trash_bar = gtk::Box::builder().spacing(8).margin_start(14).margin_end(14).margin_bottom(8).visible(false).build();
        let words = gtk::Label::builder()
            .label(tr("Things in the trash can be put back where they were."))
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .build();
        trash_bar.append(&words);
        let empty = gtk::Button::builder().label(tr("Empty the trash")).action_name("win.empty-trash").build();
        trash_bar.append(&empty);
        let status = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
        let picked = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
        let full = gtk::ProgressBar::builder().valign(gtk::Align::Center).visible(false).build();
        full.add_css_class("room");
        full.update_property(&[Property::Label(&tr("How full the drive is"))]);
        let free = gtk::Label::new(None);
        let foot = gtk::Box::builder().spacing(18).build();
        foot.add_css_class("foot");
        for w in [status.upcast_ref::<gtk::Widget>(), picked.upcast_ref(), full.upcast_ref(), free.upcast_ref(), more.upcast_ref()] {
            foot.append(w);
        }
        let jobs = jobs::Jobs::new();
        let middle = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        middle.set_vexpand(true);
        middle.append(&tabs);
        middle.append(&preview_box);
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let top = iterum_ui::head::row(&bar);
        mark_first(&top, !set.sidebar);
        right.append(&top);
        right.append(&trash_bar);
        right.append(&middle);
        right.append(&jobs.widget);
        right.append(&foot);
        right.add_css_class("main");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.append(&side);
        row.append(&right);
        let (width, height) = iterum_ui::head::size(&live.get(), 860, 540);
        let window = gtk::ApplicationWindow::builder().application(app).default_width(width).default_height(height).build();
        let me = Rc::new(Self {
            window,
            live: live.clone(),
            tabs,
            all: RefCell::default(),
            path,
            path_stack,
            path_text,
            search,
            places: RefCell::default(),
            side,
            preview: panel,
            preview_box,
            status,
            picked,
            full,
            free,
            trash_bar,
            jobs,
            space: Cell::new(0),
            room: Cell::new(Room::Plenty),
        });
        OPEN.with(|o| {
            o.borrow_mut().retain(|w| w.strong_count() > 0);
            o.borrow_mut().push(Rc::downgrade(&me));
        });
        me.make_places();
        me.actions();
        me.wire();
        let weak = Rc::downgrade(&me);
        me.window.set_child(Some(&Fold::new(&row, move |room| {
            let Some(m) = weak.upgrade() else { return };
            m.room.set(room);
            views.set_visible(room == Room::Plenty);
            forward.set_visible(room > Room::Little);
            m.full.set_opacity(if room > Room::Little { 1.0 } else { 0.0 });
            if let Some(p) = &*m.places.borrow() {
                p.only_signs(room < Room::Plenty);
            }
            m.search.set_visible(room > Room::Little);
            look.set_visible(room == Room::Little);
            m.preview_box.set_visible(room == Room::Plenty);
            m.show_columns();
        })));
        me
    }

    fn show_columns(&self) {
        let n = match self.room.get() {
            Room::Plenty => 4,
            Room::Some => 2,
            Room::Little => 1,
        };
        for t in self.all.borrow().iter() {
            t.pane.show_columns(n);
        }
    }

    fn make_places(self: &Rc<Self>) {
        let (a, b, c) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
        let p = places::Places::new(
            Rc::new(move |f| {
                if let Some(m) = a.upgrade() {
                    m.go(f);
                    m.focus();
                }
            }),
            Rc::new(move |files, to, copy| {
                if let Some(m) = b.upgrade() {
                    m.dropped(files, to, copy);
                }
            }),
            Rc::new(move |e| {
                if let Some(m) = c.upgrade() {
                    ask::tell(&m.window, &tr("This drive can't be used"), e);
                }
            }),
        );
        self.side.append(&p.widget);
        self.places.replace(Some(p));
    }

    fn wire(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.tabs.connect_switch_page(move |_, _, _| {
            let weak = weak.clone();
            // The new page is only the current one after this.
            glib::idle_add_local_once(move || {
                if let Some(m) = weak.upgrade() {
                    m.shown();
                    m.focus();
                }
            });
        });
        let weak = Rc::downgrade(self);
        self.path_text.connect_activate(move |e| {
            if let Some(m) = weak.upgrade() {
                let text = e.text();
                let home = glib::home_dir();
                let text = if text == "~" {
                    home.to_string_lossy().into_owned()
                } else {
                    text.strip_prefix("~/").map_or_else(|| text.to_string(), |r| home.join(r).to_string_lossy().into_owned())
                };
                let f = if text.contains("://") {
                    gio::File::for_uri(&text)
                } else {
                    m.tab()
                        .map(|t| t.pane.folder())
                        .and_then(|f| f.path())
                        .map_or_else(|| gio::File::for_path(&text), |p| gio::File::for_path(p.join(&text)))
                };
                m.path_stack.set_visible_child_name("buttons");
                match f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) {
                    gio::FileType::Regular => {
                        if let Some(p) = f.parent() {
                            m.go(&p);
                            m.choose(vec![f]);
                        }
                    }
                    gio::FileType::Unknown if f.is_native() => ask::tell(&m.window, &tr("There is no such folder"), &text),
                    _ => m.go(&f),
                }
                m.focus();
            }
        });
        let leave = |m: &Rc<Self>| {
            m.path_stack.set_visible_child_name("buttons");
            m.focus();
        };
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, k, _, _| {
            if k == gdk::Key::Escape
                && let Some(m) = weak.upgrade()
            {
                leave(&m);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.path_text.add_controller(keys);
        // A click on the empty part of the path lets the user type one.
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |g, _, x, y| {
            let on_button = g
                .widget()
                .and_then(|w| w.pick(x, y, gtk::PickFlags::DEFAULT))
                .is_some_and(|w| w.is::<gtk::Button>() || w.ancestor(gtk::Button::static_type()).is_some());
            if let Some(m) = weak.upgrade().filter(|_| !on_button) {
                m.type_path();
            }
        });
        self.path_stack.add_controller(click);

        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |e| {
            if let Some(t) = weak.upgrade().and_then(|m| m.tab()) {
                t.pane.search(&e.text());
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |_| {
            if let Some(m) = weak.upgrade() {
                m.focus();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_stop_search(move |e| {
            e.set_text("");
            if let Some(m) = weak.upgrade() {
                m.search.set_visible(m.room.get() > Room::Little);
                m.focus();
            }
        });
        // Keys such as Delete and Ctrl+C mean something else in a text box.
        let (weak, inside) = (Rc::downgrade(self), Cell::new(false));
        self.window.connect_focus_widget_notify(move |w| {
            let text = gtk::prelude::GtkWindowExt::focus(w).is_some_and(|f| f.is::<gtk::Text>());
            if inside.replace(text) == text {
                return;
            }
            if let Some(app) = weak.upgrade().and_then(|m| m.window.application()) {
                for (a, keys) in KEYS.iter().filter(|(a, _)| TEXT_KEYS.contains(a)) {
                    app.set_accels_for_action(a, if text { &[] } else { keys });
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.live.follow(&self.window, move |c| {
            if let Some(m) = weak.upgrade().filter(|_| c.contains(&"file-manager")) {
                let s: FileManager = m.live.get();
                m.side.set_visible(s.sidebar);
                m.preview_box.set_reveal_child(s.preview);
                m.preview.set_width_request(s.preview_width as i32);
                m.show_state();
                m.chosen();
            }
        });
        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |w| {
            // What is still going on is finished first, out of sight.
            if let Some(m) = weak.upgrade().filter(|m| m.jobs.running()) {
                w.set_visible(false);
                let w = w.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
                    if m.jobs.running() {
                        return glib::ControlFlow::Continue;
                    }
                    w.destroy();
                    glib::ControlFlow::Break
                });
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        let keep = RefCell::new(Some(self.clone()));
        self.window.connect_destroy(move |_| drop(keep.take()));
    }

    // -- tabs

    fn tab(&self) -> Option<Rc<Tab>> {
        let page = self.tabs.nth_page(self.tabs.current_page())?;
        self.all.borrow().iter().find(|t| t.page == page).cloned()
    }

    fn add_tab(self: &Rc<Self>, folder: &gio::File) {
        let pane = Pane::new(&self.live);
        let host: Weak<dyn Host> = Rc::downgrade(&(self.clone() as Rc<dyn Host>));
        pane.host.replace(Some(host));
        let title = gtk::Label::builder()
            .ellipsize(pango::EllipsizeMode::End)
            .width_chars(14)
            .max_width_chars(20)
            .xalign(0.0)
            .hexpand(true)
            .build();
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.append(&title);
        let close = icon_button("window-close-symbolic", &tr("Close tab"));
        close.add_css_class("flat");
        head.append(&close);
        let page: gtk::Widget = pane.widget.clone().upcast();
        let tab = Rc::new(Tab { pane, page: page.clone(), title, back: RefCell::default(), forward: RefCell::default() });
        self.all.borrow_mut().push(tab.clone());
        let n = self.tabs.append_page(&page, Some(&head));
        self.tabs.set_tab_reorderable(&page, true);
        self.tabs.set_show_tabs(self.tabs.n_pages() > 1);
        self.tabs.set_current_page(Some(n));
        let (weak, p) = (Rc::downgrade(self), page.downgrade());
        close.connect_clicked(move |_| {
            if let (Some(m), Some(p)) = (weak.upgrade(), p.upgrade()) {
                m.close_tab(&p);
            }
        });
        self.show_columns();
        self.show_folder(&tab, folder);
        self.focus();
    }

    fn close_tab(self: &Rc<Self>, page: &gtk::Widget) {
        if self.tabs.n_pages() <= 1 {
            self.window.close();
            return;
        }
        self.tabs.remove_page(self.tabs.page_num(page));
        self.all.borrow_mut().retain(|t| t.page != *page);
        self.tabs.set_show_tabs(self.tabs.n_pages() > 1);
    }

    fn focus(&self) {
        if let Some(t) = self.tab() {
            t.pane.grab_focus();
        }
    }

    // -- going places

    fn go(self: &Rc<Self>, to: &gio::File) {
        let Some(t) = self.tab() else { return };
        let from = t.pane.folder();
        if !from.equal(to) {
            t.back.borrow_mut().push(from);
            t.forward.borrow_mut().clear();
        }
        self.show_folder(&t, to);
    }

    fn step(self: &Rc<Self>, back: bool) {
        let Some(t) = self.tab() else { return };
        let (from, to) = if back { (&t.back, &t.forward) } else { (&t.forward, &t.back) };
        let Some(next) = from.borrow_mut().pop() else { return };
        let here = t.pane.folder();
        to.borrow_mut().push(here.clone());
        self.show_folder(&t, &next);
        // Going back shows where you were.
        if here.parent().is_some_and(|p| p.equal(&next)) {
            t.pane.choose(vec![here]);
        }
    }

    fn show_folder(self: &Rc<Self>, t: &Rc<Tab>, to: &gio::File) {
        self.search.set_text("");
        t.pane.go(to);
        t.title.set_label(&title_of(to));
        self.shown();
    }

    /// Updates everything around the files to the folder of the current tab.
    fn shown(self: &Rc<Self>) {
        let Some(t) = self.tab() else { return };
        let here = t.pane.folder();
        self.window.set_title(Some(&title_of(&here)));
        if let Some(p) = self.places.borrow().as_ref() {
            p.mark(&here);
        }
        let trash = here.has_uri_scheme("trash");
        self.trash_bar.set_visible(trash);
        while let Some(c) = self.path.first_child() {
            self.path.remove(&c);
        }
        let mut way = vec![here.clone()];
        while let Some(p) = way.last().and_then(gio::File::parent) {
            // Inside the home folder, what is above it is rarely wanted.
            if way.last().is_some_and(|w| w.path().is_some_and(|p| p == glib::home_dir())) {
                break;
            }
            way.push(p);
        }
        for f in way.iter().rev() {
            let b = gtk::Button::with_label(&title_of(f));
            b.update_property(&[Property::Label(&title_of(f))]);
            let (weak, f) = (Rc::downgrade(self), f.clone());
            b.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.go(&f);
                    m.focus();
                }
            });
            self.path.append(&b);
            if self.path.last_child().is_some() && !f_is_last(&way, &self.path) {
                let s = gtk::Label::new(Some("›"));
                s.add_css_class("muted");
                self.path.append(&s);
            }
        }
        self.show_state();
        self.chosen();
        self.read_space(&here);
    }

    fn read_space(self: &Rc<Self>, here: &gio::File) {
        let round = self.space.get() + 1;
        self.space.set(round);
        let (weak, f) = (Rc::downgrade(self), here.clone());
        glib::spawn_future_local(async move {
            let free = gio::spawn_blocking(move || {
                f.query_filesystem_info("filesystem::free,filesystem::size", gio::Cancellable::NONE)
                    .map(|i| (i.attribute_uint64("filesystem::free"), i.attribute_uint64("filesystem::size")))
            });
            if let (Ok(r), Some(m)) = (free.await, weak.upgrade())
                && m.space.get() == round
            {
                // The trash and the network have no size of their own.
                let (free, all) = r.unwrap_or_default();
                m.free.set_label(&if free > 0 { format!("{} {}", item::size(free), tr("free")) } else { String::new() });
                m.full.set_visible(all > 0);
                m.full.set_fraction(if all > 0 { 1.0 - (free as f64 / all as f64).clamp(0.0, 1.0) } else { 0.0 });
            }
        });
    }

    fn type_path(&self) {
        if let Some(t) = self.tab() {
            let f = t.pane.folder();
            self.path_text.set_text(&f.path().map_or_else(|| f.uri().to_string(), |p| p.to_string_lossy().into_owned()));
            self.path_stack.set_visible_child_name("text");
            self.path_text.grab_focus();
            self.path_text.select_region(0, -1);
        }
    }

    fn choose(&self, files: Vec<gio::File>) {
        if let Some(t) = self.tab() {
            t.pane.choose(files);
        }
    }

    fn files(&self) -> Vec<gio::FileInfo> {
        self.tab().map(|t| t.pane.chosen()).unwrap_or_default()
    }

    fn here(&self) -> gio::File {
        self.tab().map_or_else(|| gio::File::for_path(glib::home_dir()), |t| t.pane.folder())
    }

    /// Greys out what can't be done, and marks what is on.
    fn show_state(&self) {
        let Some(t) = self.tab() else { return };
        let n = t.pane.chosen().len();
        let here = t.pane.folder();
        let trash = here.has_uri_scheme("trash");
        let on = |name: &str, on: bool| {
            if let Some(a) = self.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                a.set_enabled(on);
            }
        };
        on("back", !t.back.borrow().is_empty());
        on("forward", !t.forward.borrow().is_empty());
        on("up", here.parent().is_some());
        for a in ["copy", "copy-path", "mail", "properties", "open"] {
            on(a, n > 0);
        }
        for a in ["cut", "trash", "rename", "compress"] {
            on(a, n > 0 && !trash);
        }
        on("rename", n == 1 && !trash);
        on("delete", n > 0);
        on("open-with", n == 1);
        on("restore", trash && n > 0);
        for a in ["paste", "new-folder", "new-file"] {
            on(a, !trash);
        }
        on("terminal", here.path().is_some());
        let s: FileManager = self.live.get();
        for (name, v) in [("view", s.view.as_str().to_variant()), ("hidden", s.hidden.to_variant()), ("preview", s.preview.to_variant())] {
            if let Some(a) = self.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                a.set_state(&v);
            }
        }
    }

    // -- doing things

    fn report(self: &Rc<Self>, what: &str, r: &Report) {
        if !r.failed.is_empty() {
            let mut lines: Vec<String> =
                r.failed.iter().take(8).map(|(n, e)| if n.is_empty() { e.clone() } else { format!("{n}: {e}") }).collect();
            if r.failed.len() > 8 {
                lines.push(format!("… {} {}", r.failed.len() - 8, tr("more")));
            }
            ask::tell(&self.window, what, &lines.join("\n"));
        }
        if !r.made.is_empty() {
            let here = self.here();
            let mine: Vec<gio::File> = r.made.iter().filter(|f| f.parent().is_some_and(|p| p.equal(&here))).cloned().collect();
            if !mine.is_empty() {
                self.choose(mine);
            }
        }
    }

    fn run(self: &Rc<Self>, title: &str, problem: &str, job: impl FnOnce() -> Job + Send + 'static) {
        let (me, problem) = (self.clone(), tr(problem));
        self.jobs.run(&tr(title), job, false, move |r| me.report(&problem, &r));
    }

    fn transfer(self: &Rc<Self>, files: Vec<gio::File>, to: gio::File, moving: bool) {
        if files.is_empty() {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let (f, t) = (files.clone(), to.clone());
            let taken = gio::spawn_blocking(move || ops::conflicts(&f, &t)).await.unwrap_or_default();
            let answer = if taken.is_empty() {
                Taken::Skip
            } else {
                let names = taken.iter().take(6).cloned().collect::<Vec<_>>().join("\n");
                let title = if taken.len() == 1 {
                    tr("There is already something with this name")
                } else {
                    format!("{} {}", taken.len(), tr("names are already taken"))
                };
                match ask::choose(&me.window, &title, &names, &["Cancel", "Skip", "Replace", "Keep both"]).await {
                    1 => Taken::Skip,
                    2 => Taken::Replace,
                    3 => Taken::KeepBoth,
                    _ => return,
                }
            };
            if moving {
                me.run("Moving", "Not everything could be moved", move || Job::Move { from: files, to, taken: answer });
            } else {
                me.run("Copying", "Not everything could be copied", move || Job::Copy { from: files, to, taken: answer });
            }
        });
    }

    /// Starts a letter with the chosen files in it.
    fn mail(self: &Rc<Self>) {
        let mut c = std::process::Command::new("xdg-email");
        for i in self.files().iter().filter(|i| !item::is_folder(i)) {
            if let Some(p) = item::file(i).path() {
                c.arg("--attach").arg(p);
            }
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let sent = gio::spawn_blocking(move || c.stdin(std::process::Stdio::null()).status()).await;
            if !matches!(sent, Ok(Ok(s)) if s.success()) {
                ask::tell(
                    &me.window,
                    &tr("No letter could be started"),
                    &tr("Install and set up a program for e-mail first, such as Thunderbird."),
                );
            }
        });
    }

    fn open_all(self: &Rc<Self>, in_tabs: bool) {
        for i in self.files().iter().take(20) {
            if in_tabs && item::is_folder(i) {
                self.add_tab(&item::file(i));
            } else {
                self.open(i);
            }
        }
    }

    fn open_file(self: &Rc<Self>, i: &gio::FileInfo) {
        let f = item::file(i);
        let kind = i.content_type().unwrap_or_default();
        // A program that was just downloaded shouldn't start by accident.
        let program = gio::content_type_can_be_executable(&kind)
            && i.boolean("access::can-execute")
            && f.path().is_some()
            && !gio::content_type_is_a(&kind, "text/plain");
        if program {
            let (me, path) = (self.clone(), f.path().unwrap_or_default());
            glib::spawn_future_local(async move {
                let words = tr("Only start programs from places you trust.");
                if ask::choose(&me.window, &format!("{} {}?", tr("Start"), ops::name_of(&f)), &words, &["Cancel", "Start"]).await == 1
                    && let Err(e) = std::process::Command::new(&path).current_dir(path.parent().unwrap_or(&path)).spawn()
                {
                    ask::tell(&me.window, &tr("This program didn't start"), &e.to_string());
                }
            });
            return;
        }
        match gio::AppInfo::default_for_type(&kind, false).or_else(|| gio::AppInfo::default_for_type(&kind, true)) {
            Some(a) => self.start(&a, &f),
            None => self.open_with(i),
        }
    }

    fn start(&self, a: &gio::AppInfo, f: &gio::File) {
        let context = gdk::Display::default().map(|d| d.app_launch_context());
        if let Err(e) = a.launch(std::slice::from_ref(f), context.as_ref()) {
            ask::tell(&self.window, &tr("This can't be opened"), e.message());
        }
    }

    fn open_with(self: &Rc<Self>, i: &gio::FileInfo) {
        let (me, f) = (self.clone(), item::file(i));
        let kind = i.content_type().unwrap_or_else(|| "application/octet-stream".into());
        let k = kind.clone();
        ask::program(&self.window, &kind, move |a, always| {
            if always && let Err(e) = a.set_as_default_for_type(&k) {
                eprintln!("{e}");
            }
            me.start(&a, &f);
        });
    }

    fn rename(self: &Rc<Self>) {
        let files = self.files();
        let [i] = files.as_slice() else { return };
        let (me, f) = (self.clone(), item::file(i));
        let old = ops::name_of(&f);
        let o = old.clone();
        ask::name(&self.window, &tr("Rename"), &old, &tr("Rename"), move |new| {
            if let Some(p) = f.parent().filter(|_| new != o) {
                let to = p.child(&new);
                me.run("Renaming", "The name couldn't be changed", move || Job::Place(vec![(f, to)]));
            }
        });
    }

    fn make(self: &Rc<Self>, folder: bool) {
        let me = self.clone();
        let (title, usual) =
            if folder { (tr("New folder"), tr("New folder")) } else { (tr("New text file"), format!("{}.txt", tr("New file"))) };
        let usual = ops::name_of(&ops::free_place(&self.here(), &usual));
        ask::name(&self.window, &title, &usual, &tr("Make"), move |name| {
            let f = me.here().child(&name);
            let done = if folder {
                f.make_directory(gio::Cancellable::NONE)
            } else {
                f.create(gio::FileCreateFlags::NONE, gio::Cancellable::NONE).map(drop)
            };
            match done {
                Ok(()) => {
                    jobs::remember(Undo::Trash(vec![f.clone()]));
                    me.choose(vec![f]);
                }
                Err(e) => ask::tell(&me.window, &tr("This couldn't be made"), e.message()),
            }
        });
    }

    fn throw_away(self: &Rc<Self>, for_good: bool) {
        let files: Vec<gio::File> = self.files().iter().map(item::file).collect();
        if files.is_empty() {
            return;
        }
        let in_trash = self.here().has_uri_scheme("trash");
        let me = self.clone();
        glib::spawn_future_local(async move {
            let what = if files.len() == 1 { ops::name_of(&files[0]) } else { format!("{} {}", files.len(), tr("things")) };
            if for_good || in_trash {
                if ask::choose(
                    &me.window,
                    &format!("{} {what}?", tr("Delete for good:")),
                    &tr("This can't be taken back."),
                    &["Cancel", "Delete"],
                )
                .await
                    == 1
                {
                    me.run("Deleting", "Not everything could be deleted", move || Job::Delete(files));
                }
                return;
            }
            if me.live.get::<FileManager>().confirm_trash
                && ask::choose(&me.window, &format!("{} {what}?", tr("Move to the trash:")), "", &["Cancel", "Move to the trash"]).await
                    != 1
            {
                return;
            }
            let (m, all) = (me.clone(), files.clone());
            me.jobs.run(
                &tr("Moving to the trash"),
                move || Job::Trash(files),
                false,
                move |r| {
                    // Some drives have no trash.
                    if r.failed.len() == all.len() && !r.stopped {
                        let m = m.clone();
                        glib::spawn_future_local(async move {
                            let why = r.failed.first().map(|(_, e)| e.clone()).unwrap_or_default();
                            if ask::choose(&m.window, &tr("There is no trash here. Delete for good?"), &why, &["Cancel", "Delete"]).await
                                == 1
                            {
                                m.run("Deleting", "Not everything could be deleted", move || Job::Delete(all));
                            }
                        });
                    } else {
                        m.report(&tr("Not everything could be moved to the trash"), &r);
                    }
                },
            );
        });
    }

    fn restore(self: &Rc<Self>) {
        let pairs: Vec<(gio::File, gio::File)> = self
            .files()
            .iter()
            .filter_map(|i| Some((item::file(i), gio::File::for_path(i.attribute_byte_string("trash::orig-path")?.as_str()))))
            .collect();
        self.run("Putting back", "Not everything could be put back", move || {
            // The folder it was in may be gone too.
            for (_, to) in &pairs {
                if let Some(p) = to.parent() {
                    let _ = p.make_directory_with_parents(gio::Cancellable::NONE);
                }
            }
            Job::Place(pairs)
        });
    }

    fn empty_trash(self: &Rc<Self>) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            if ask::choose(&me.window, &tr("Empty the trash?"), &tr("Everything in it is deleted for good."), &["Cancel", "Empty"]).await
                == 1
            {
                me.run("Emptying the trash", "Not everything could be deleted", || {
                    let t = gio::File::for_uri("trash:///");
                    let all = t.enumerate_children("standard::name", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE);
                    Job::Delete(all.map(|a| a.filter_map(Result::ok).map(|i| t.child(i.name())).collect()).unwrap_or_default())
                });
            }
        });
    }

    fn undo(self: &Rc<Self>) {
        let Some(u) = jobs::last() else { return };
        let me = self.clone();
        self.jobs.run(
            &tr("Taking back"),
            move || ops::back(&u),
            true,
            move |r| me.report(&tr("This couldn't be taken back completely"), &r),
        );
    }

    fn paste(self: &Rc<Self>) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let board = me.window.clipboard();
            let here = me.here();
            match clip::get(&board).await {
                clip::Paste::Files(files, cut) => {
                    if cut {
                        clip::forget_cut();
                        // It is somewhere else now, so it can't be pasted again.
                        let _ = board.set_content(gdk::ContentProvider::NONE);
                    }
                    me.transfer(files, here, cut);
                }
                clip::Paste::Picture(t) => {
                    let f = ops::free_place(&here, &format!("{}.png", tr("Picture")));
                    let png = t.save_to_png_bytes();
                    match f.replace_contents(&png, None, false, gio::FileCreateFlags::NONE, gio::Cancellable::NONE) {
                        Ok(_) => {
                            jobs::remember(Undo::Trash(vec![f.clone()]));
                            me.choose(vec![f]);
                        }
                        Err(e) => ask::tell(&me.window, &tr("The picture couldn't be saved"), e.message()),
                    }
                }
                clip::Paste::Nothing => {}
            }
        });
    }

    fn take(self: &Rc<Self>, cut: bool) {
        let files: Vec<gio::File> = self.files().iter().map(item::file).collect();
        clip::put(&self.window.clipboard(), &files, cut);
        if let Some(t) = self.tab().filter(|_| cut) {
            t.pane.redraw();
        }
    }

    /// Runs something slow that isn't one of our own operations, such as unpacking.
    fn work(self: &Rc<Self>, problem: String, f: impl FnOnce() -> Result<std::path::PathBuf, String> + Send + 'static) {
        let me = self.clone();
        let hold = self.window.application().map(|a| a.hold());
        self.window.set_cursor_from_name(Some("progress"));
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(f).await.unwrap_or_else(|_| Err(tr("Something went wrong.")));
            me.window.set_cursor(None);
            match r {
                Ok(p) => {
                    let f = gio::File::for_path(p);
                    jobs::remember(Undo::Trash(vec![f.clone()]));
                    me.choose(vec![f]);
                }
                Err(e) => ask::tell(&me.window, &problem, &e),
            }
            drop(hold);
        });
    }

    fn extract(self: &Rc<Self>) {
        for i in self.files() {
            if let Some(p) = item::file(&i).path() {
                self.work(tr("This couldn't be unpacked"), move || archive::unpack(&p));
            }
        }
    }

    fn compress(self: &Rc<Self>) {
        let Some(folder) = self.here().path() else { return };
        let names: Vec<String> = self.files().iter().map(|i| ops::name_of(&item::file(i))).collect();
        let Some(first) = names.first() else { return };
        let usual = format!("{}.zip", if names.len() == 1 { first.clone() } else { tr("Files") });
        let me = self.clone();
        ask::name(&self.window, &tr("Pack into one file"), &usual, &tr("Pack"), move |name| {
            let name = if archive::stem(&name).is_some() { name } else { format!("{name}.zip") };
            let to = folder.join(name);
            me.work(tr("This couldn't be packed"), move || archive::pack(&folder, &names, &to).map(|()| to));
        });
    }

    fn set(&self, key: &str, v: Value) {
        if let Err(e) = self.live.set("file-manager", key, Some(v)) {
            eprintln!("{e}");
        }
    }

    fn actions(self: &Rc<Self>) {
        let add = |name: &str, f: fn(&Rc<Window>)| {
            let a = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            a.connect_activate(move |_, _| {
                if let Some(m) = weak.upgrade() {
                    f(&m);
                }
            });
            self.window.add_action(&a);
        };
        add("back", |m| m.step(true));
        add("forward", |m| m.step(false));
        add("up", |m| {
            let here = m.here();
            if let Some(p) = here.parent() {
                m.go(&p);
                m.choose(vec![here]);
            }
        });
        add("home", |m| m.go(&gio::File::for_path(glib::home_dir())));
        add("reload", |m| {
            if let Some(t) = m.tab() {
                t.pane.reload();
            }
        });
        add("path", |m| m.type_path());
        add("search", |m| {
            // It stays until it is left empty.
            m.search.set_visible(true);
            m.search.grab_focus();
        });
        add("new-tab", |m| m.add_tab(&m.here()));
        add("close-tab", |m| {
            if let Some(t) = m.tab() {
                m.close_tab(&t.page);
            }
        });
        add("new-window", |m| {
            if let Some(a) = m.window.application() {
                open(&a, &m.live, &m.here(), vec![]);
            }
        });
        add("next-tab", |m| m.tabs.set_current_page(Some((m.tabs.current_page().unwrap_or(0) + 1) % m.tabs.n_pages().max(1))));
        add("previous-tab", |m| {
            let n = m.tabs.n_pages().max(1);
            m.tabs.set_current_page(Some((m.tabs.current_page().unwrap_or(0) + n - 1) % n));
        });
        add("copy", |m| m.take(false));
        add("cut", |m| m.take(true));
        add("paste", |m| m.paste());
        add("undo", |m| m.undo());
        add("select-all", |m| {
            if let Some(t) = m.tab() {
                t.pane.selection.select_all();
            }
        });
        add("rename", |m| m.rename());
        add("mail", |m| m.mail());
        add("copy-path", |m| {
            let paths: Vec<String> = m.files().iter().filter_map(|i| Some(item::file(i).path()?.to_string_lossy().into_owned())).collect();
            m.window.clipboard().set_text(&paths.join("\n"));
        });
        add("trash", |m| m.throw_away(false));
        add("delete", |m| m.throw_away(true));
        add("restore", |m| m.restore());
        add("empty-trash", |m| m.empty_trash());
        add("new-folder", |m| m.make(true));
        add("new-file", |m| m.make(false));
        add("open", |m| m.open_all(false));
        add("open-tab", |m| m.open_all(true));
        add("open-with", |m| {
            if let Some(i) = m.files().first() {
                m.open_with(i);
            }
        });
        add("properties", |m| preview::properties(&m.window, &m.files()));
        add("bluetooth", |m| {
            let all = m.files().iter().filter_map(|f| item::file(f).path()).collect();
            iterum_ui::send::files(Some(m.window.upcast_ref()), all, None);
        });
        add("extract", |m| m.extract());
        add("compress", |m| m.compress());
        add("terminal", |m| {
            let folder = m.files().first().filter(|i| item::is_folder(i)).map_or_else(|| m.here(), item::file);
            if let Some(p) = folder.path()
                && let Err(e) = std::process::Command::new("iterum-terminal").arg("--directory").arg(p).spawn()
            {
                ask::tell(&m.window, &tr("The terminal didn't start"), &e.to_string());
            }
        });
        add("wallpaper", |m| {
            if let Some(p) = m.files().first().and_then(|i| item::file(i).path())
                && let Err(e) = m.live.set("wallpaper", "picture", Some(Value::Text(p.to_string_lossy().into_owned())))
            {
                ask::tell(&m.window, &tr("This picture can't be used"), &e.to_string());
            }
        });
        add("mark", |m| {
            let f = m.files().first().filter(|i| item::is_folder(i)).map_or_else(|| m.here(), item::file);
            if let Err(e) = places::toggle_bookmark(&f) {
                ask::tell(&m.window, &tr("This folder can't be marked"), &e.to_string());
            }
            if let Some(p) = m.places.borrow().as_ref() {
                p.fill();
                p.mark(&m.here());
            }
        });
        add("settings", |_| {
            let _ = std::process::Command::new("iterum-settings").arg("file-manager").spawn();
        });
        add("bigger", |m| m.resize(1.25));
        add("smaller", |m| m.resize(0.8));
        for (name, key) in [("hidden", "hidden"), ("preview", "preview")] {
            let a = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let weak = Rc::downgrade(self);
            a.connect_activate(move |a, _| {
                if let Some(m) = weak.upgrade() {
                    let on = a.state().and_then(|s| s.get::<bool>()).unwrap_or(false);
                    m.set(key, Value::Bool(!on));
                }
            });
            self.window.add_action(&a);
        }
        let a = gio::SimpleAction::new_stateful("view", Some(glib::VariantTy::STRING), &"details".to_variant());
        let weak = Rc::downgrade(self);
        a.connect_activate(move |_, v| {
            if let (Some(m), Some(v)) = (weak.upgrade(), v.and_then(|v| v.str())) {
                m.set("view", Value::Text(v.into()));
            }
        });
        self.window.add_action(&a);
    }

    fn resize(&self, by: f64) {
        let s: FileManager = self.live.get();
        if s.view != FilesView::Icons {
            return self.set("view", Value::Text("icons".into()));
        }
        self.set("icon-size", Value::Int(((f64::from(s.icon_size) * by).round() as i64).clamp(24, 256)));
    }
}

fn f_is_last(way: &[gio::File], path: &gtk::Box) -> bool {
    let mut n = 0;
    let mut c = path.first_child();
    while let Some(w) = c {
        n += usize::from(w.is::<gtk::Button>());
        c = w.next_sibling();
    }
    n == way.len()
}

fn title_of(f: &gio::File) -> String {
    if f.path().is_some_and(|p| p == glib::home_dir()) {
        return tr("Home");
    }
    match f.uri().as_str() {
        "file:///" => tr("This PC"),
        "trash:///" => tr("Trash"),
        "network:///" => tr("Network"),
        _ => ops::name_of(f),
    }
}

impl Host for Window {
    fn open(&self, i: &gio::FileInfo) {
        // The trait works with plain references, and the window needs its shared self.
        let Some(me) = self.window_rc() else { return };
        if item::is_folder(i) {
            me.go(&item::file(i));
            return;
        }
        // Shortcuts to places on the network and in drives.
        if let Some(target) = i
            .attribute_string("standard::target-uri")
            .filter(|_| matches!(i.file_type(), gio::FileType::Shortcut | gio::FileType::Mountable))
        {
            me.go(&gio::File::for_uri(&target));
            return;
        }
        me.open_file(i);
    }

    fn menu(&self, at: &gtk::Widget, x: f64, y: f64) {
        self.show_state();
        let files = self.files();
        let trash = self.here().has_uri_scheme("trash");
        let m = gio::Menu::new();
        match files.as_slice() {
            [] if trash => section(&m, &[("Empty the trash", "empty-trash"), ("Select all", "select-all")]),
            [] => {
                section(&m, &[("New folder", "new-folder"), ("New text file", "new-file")]);
                section(&m, &[("Paste", "paste"), ("Select all", "select-all"), ("Undo", "undo")]);
                let marked = places::is_bookmark(&self.here());
                section(
                    &m,
                    &[
                        ("Open in Terminal", "terminal"),
                        (if marked { "Remove from the marked folders" } else { "Mark this folder" }, "mark"),
                        ("Show hidden files", "hidden"),
                    ],
                );
            }
            _ if trash => {
                section(&m, &[("Put back", "restore")]);
                section(&m, &[("Delete for good", "delete"), ("Properties", "properties")]);
            }
            _ => {
                let one = files.len() == 1;
                let folder = item::is_folder(&files[0]);
                let mut open = vec![("Open", "open")];
                if folder {
                    open.push(("Open in a new tab", "open-tab"));
                    open.push(("Open in Terminal", "terminal"));
                } else if one {
                    open.push(("Open with…", "open-with"));
                }
                section(&m, &open);
                section(&m, &[("Cut", "cut"), ("Copy", "copy")]);
                let mut more = Vec::new();
                if files.iter().all(|i| archive::stem(&i.display_name()).is_some()) {
                    more.push(("Unpack here", "extract"));
                }
                more.push(("Pack into one file…", "compress"));
                // Only where there is a radio. The kernel knows without asking anybody.
                let radio = std::fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut d| d.next().is_some())
                    || std::env::var_os("ITERUM_RADIO").is_some();
                if radio && !files.iter().any(item::is_folder) {
                    more.push(("Send by Bluetooth…", "bluetooth"));
                }
                if one && files[0].content_type().is_some_and(|t| gio::content_type_is_a(&t, "image/*")) {
                    more.push(("Use as wallpaper", "wallpaper"));
                }
                if one && folder {
                    more.push((
                        if places::is_bookmark(&item::file(&files[0])) { "Remove from the marked folders" } else { "Mark this folder" },
                        "mark",
                    ));
                }
                section(&m, &more);
                section(&m, &[("Rename…", "rename"), ("Move to the trash", "trash"), ("Properties", "properties")]);
            }
        }
        let p = gtk::PopoverMenu::from_model(Some(&m));
        // On the window, because rows are made again when files change.
        let (x, y) = at
            .compute_point(&self.window, &gtk::graphene::Point::new(x as f32, y as f32))
            .map_or((x, y), |p| (f64::from(p.x()), f64::from(p.y())));
        p.set_parent(&self.window);
        p.set_has_arrow(false);
        p.set_halign(gtk::Align::Start);
        p.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        p.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        p.popup();
    }

    fn dropped(&self, files: Vec<gio::File>, to: gio::File, copy: bool) {
        let Some(me) = self.window_rc() else { return };
        if to.has_uri_scheme("trash") {
            me.run("Moving to the trash", "Not everything could be moved to the trash", move || Job::Trash(files));
            return;
        }
        // Dropping where it already is means nothing.
        if !copy && files.iter().all(|f| f.parent().is_some_and(|p| p.equal(&to))) {
            return;
        }
        glib::spawn_future_local(async move {
            let (f, t) = (files.clone(), to.clone());
            // As everywhere: on the same drive it moves, to another one it copies.
            let same = gio::spawn_blocking(move || {
                let id = |f: &gio::File| {
                    f.query_info("id::filesystem", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
                        .ok()
                        .and_then(|i| i.attribute_string("id::filesystem"))
                };
                f.first().and_then(id) == id(&t)
            });
            let same = same.await.unwrap_or(false);
            me.transfer(files, to, same && !copy);
        });
    }

    fn chosen(&self) {
        self.show_state();
        let files = self.files();
        let count = self.tab().map_or(0, |t| t.pane.count());
        self.status.set_label(&item::things(count));
        let bytes: u64 = files.iter().filter(|i| !item::is_folder(i)).map(|i| i.size().max(0) as u64).sum();
        self.picked.set_label(&match (files.len(), bytes) {
            (0, _) => String::new(),
            (n, 0) => format!("{n} {}", tr("chosen")),
            (n, b) => format!("{n} {}, {}", tr("chosen"), item::size(b)),
        });
        if self.preview_box.reveals_child() {
            preview::fill(&self.preview, if files.len() == 1 { files.first() } else { None });
        }
    }
}

thread_local! {
    static OPEN: RefCell<Vec<Weak<Window>>> = RefCell::default();
}

impl Window {
    fn window_rc(&self) -> Option<Rc<Self>> {
        OPEN.with(|o| o.borrow().iter().filter_map(Weak::upgrade).find(|w| std::ptr::eq(&**w, self)))
    }
}
