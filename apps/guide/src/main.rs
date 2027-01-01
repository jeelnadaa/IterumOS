// SPDX-License-Identifier: GPL-3.0-or-later
//! The guide. It works without a network, and the pages about settings and shortcuts are made from
//! those of this PC, so they are never out of date.

mod book;
mod text;

use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_ui::fold::{Fold, Room};
use iterum_ui::{Live, tr};

use book::Page;

pub const APP: &str = "org.iterum.Guide";

const CSS: &str = "
.page label { line-height: 1.45; }
.page .two { font-size: 18px; font-weight: 700; margin-top: 14px; }
.page .three { font-weight: 700; margin-top: 6px; }
.page .sign { color: @it_muted; }
.page .table { background: @it_lift; border-radius: 12px; padding: 4px 6px; }
.page .cell { padding: 8px 10px; }
.page .cell.first { font-weight: 600; color: @it_muted; }
.page .code { background: @it_well; border-radius: 10px; padding: 11px 8px 11px 14px; }
.page a, .page label > link { color: @it_accent_text; }
.hits > row { padding: 10px 14px; }
.hits .where { font-size: 12px; color: @it_muted; }
";

struct App {
    window: gtk::ApplicationWindow,
    live: Live,
    pages: RefCell<Vec<Page>>,
    side: gtk::ListBox,
    /// The page of each row at the side.
    rows: RefCell<Vec<usize>>,
    body: gtk::ScrolledWindow,
    title: gtk::Label,
    back: gtk::Button,
    find: gtk::SearchEntry,
    look: gtk::Button,
    little: Cell<bool>,
    /// Results are shown instead of a page.
    searching: Cell<bool>,
    now: Cell<usize>,
    before: RefCell<Vec<usize>>,
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        app.set_accels_for_action("window.close", &["<Ctrl>w"]);
        app.set_accels_for_action("win.find", &["<Ctrl>f"]);
        app.set_accels_for_action("win.back", &["<Alt>Left"]);
    });
    let open: RefCell<Option<Rc<App>>> = RefCell::default();
    app.connect_command_line(move |app, line| {
        let mut now = open.borrow_mut();
        let me = now.get_or_insert_with(|| {
            let live = iterum_ui::start(APP);
            iterum_ui::theme::install(&live);
            let p = gtk::CssProvider::new();
            p.load_from_string(CSS);
            if let Some(d) = gtk::gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
            }
            App::new(app, live)
        });
        // `iterum-guide trouble`, or words to look for.
        let words: Vec<String> = line.arguments().iter().skip(1).filter_map(|a| a.to_str().map(String::from)).collect();
        if !words.is_empty() {
            let id = words.join(" ");
            if !me.go_to(&id) && !me.go_to(&format!("part-{id}")) {
                me.start_search();
                me.find.set_text(&id);
            }
        }
        me.window.present();
        glib::ExitCode::SUCCESS
    });
    app.run()
}

impl App {
    fn new(app: &gtk::Application, live: Live) -> Rc<Self> {
        let (width, height) = iterum_ui::head::size(&live.get(), 860, 580);
        let window =
            gtk::ApplicationWindow::builder().application(app).title(tr("Guide")).default_width(width).default_height(height).build();
        let side = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        side.add_css_class("sidebar");
        side.update_property(&[Property::Label(&tr("Pages"))]);
        let button = |icon: &str, words: String| {
            let b = iterum_ui::controls::icon_button(icon, &words);
            b.set_visible(false);
            b.set_valign(gtk::Align::Center);
            b
        };
        let find = gtk::SearchEntry::builder().placeholder_text(tr("Search")).valign(gtk::Align::Center).build();
        find.update_property(&[Property::Label(&tr("Search the guide"))]);
        let pages = live.with(book::all);
        let me = Rc::new(Self {
            window,
            live,
            pages: RefCell::new(pages),
            side,
            rows: RefCell::default(),
            body: gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build(),
            title: iterum_ui::head::title(""),
            back: button("go-previous-symbolic", tr("Back")),
            find,
            look: button("system-search-symbolic", tr("Search the guide")),
            little: Cell::new(false),
            searching: Cell::new(false),
            now: Cell::new(0),
            before: RefCell::default(),
        });
        me.build();
        me.show(0, false);
        me
    }

    fn build(self: &Rc<Self>) {
        self.fill_side();
        let scroll = gtk::ScrolledWindow::builder().child(&self.side).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
        left.add_css_class("side");
        left.append(&iterum_ui::head::side_top());
        left.append(&scroll);
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.add_css_class("main");
        let top = gtk::Box::builder().spacing(12).build();
        for w in [self.back.upcast_ref::<gtk::Widget>(), self.title.upcast_ref(), self.look.upcast_ref(), self.find.upcast_ref()] {
            top.append(w);
        }
        right.append(&iterum_ui::head::row(&top));
        right.append(&self.body);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.append(&left);
        row.append(&right);
        let me = Rc::downgrade(self);
        self.window.set_child(Some(&Fold::new(&row, move |room| {
            let Some(me) = me.upgrade() else { return };
            iterum_ui::fold::only_signs(&me.side, room < Room::Plenty);
            // In the smallest window a button takes the place of the search box, until it is needed.
            let small = room == Room::Little;
            if small != me.little.replace(small) {
                me.find.set_visible(!small || !me.find.text().is_empty());
                me.look.set_visible(!me.find.is_visible());
                me.title.set_visible(true);
            }
        })));

        let me = self.clone();
        self.side.connect_row_selected(move |_, r| {
            let page = r.and_then(|r| me.rows.borrow().get(r.index() as usize).copied());
            if let Some(p) = page.filter(|p| *p != me.now.get() || me.searching.get()) {
                me.before.borrow_mut().clear();
                me.show(p, false);
            }
        });
        let me = self.clone();
        self.find.connect_search_changed(move |e| me.search(&e.text()));
        let me = self.clone();
        self.find.connect_stop_search(move |e| {
            e.set_text("");
            if me.little.get() {
                e.set_visible(false);
                me.look.set_visible(true);
                me.title.set_visible(true);
            }
        });
        let me = self.clone();
        self.look.connect_clicked(move |_| me.start_search());
        let me = self.clone();
        self.back.connect_clicked(move |_| me.go_back());
        for (name, f) in [("find", Self::start_search as fn(&Rc<Self>)), ("back", Self::go_back)] {
            let (a, me) = (gio::SimpleAction::new(name, None), self.clone());
            a.connect_activate(move |_, _| f(&me));
            self.window.add_action(&a);
        }
        // The pages show the settings and shortcuts of now.
        let me = Rc::downgrade(self);
        std::mem::forget(self.live.on_change(move |_| {
            if let Some(me) = me.upgrade() {
                me.pages.replace(me.live.with(book::all));
                if !me.searching.get() {
                    let at = me.body.vadjustment().value();
                    me.show(me.now.get(), false);
                    let v = me.body.vadjustment();
                    glib::idle_add_local_once(move || v.set_value(at));
                }
            }
        }));
    }

    fn fill_side(self: &Rc<Self>) {
        let icon = |id: &str| match id {
            "welcome" => "starred-symbolic",
            "from-windows" | "from-mac" | "from-linux" => "computer-symbolic",
            "programs" => "folder-download-symbolic",
            "windows" => "window-symbolic",
            "shortcuts" => "input-keyboard-symbolic",
            "sound" => "audio-volume-high-symbolic",
            "bluetooth" => "bluetooth-active-symbolic",
            "devices" => "drive-harddisk-symbolic",
            "easier" => "avatar-default-symbolic",
            "safety" => "security-high-symbolic",
            "trouble" => "dialog-information-symbolic",
            "look" => "applications-graphics-symbolic",
            "commands" => "utilities-terminal-symbolic",
            _ => "view-list-symbolic",
        };
        let mut group = "";
        let mut groups = Vec::new();
        for (n, p) in self.pages.borrow().iter().enumerate().filter(|(_, p)| !p.group.is_empty()) {
            groups.push((p.group != group).then_some(p.group));
            group = p.group;
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 11);
            line.append(&gtk::Image::builder().icon_name(icon(&p.id)).pixel_size(18).build());
            line.append(&gtk::Label::builder().label(short(&p.id, &p.title)).xalign(0.0).build());
            let r = gtk::ListBoxRow::builder().child(&line).build();
            r.update_property(&[Property::Label(&p.title)]);
            self.side.append(&r);
            self.rows.borrow_mut().push(n);
        }
        self.side.set_header_func(move |r, _| {
            let head = groups.get(r.index() as usize).copied().flatten();
            let l = head.map(|h| {
                let l = gtk::Label::builder().label(tr(h)).xalign(0.0).build();
                l.add_css_class("heading");
                l
            });
            r.set_header(l.as_ref());
        });
    }

    fn start_search(self: &Rc<Self>) {
        if self.little.get() {
            self.find.set_visible(true);
            self.look.set_visible(false);
            self.title.set_visible(false);
        }
        self.find.grab_focus();
    }

    fn go_to(self: &Rc<Self>, id: &str) -> bool {
        let at = self.pages.borrow().iter().position(|p| p.id == id);
        if let Some(n) = at {
            self.show(n, true);
        }
        at.is_some()
    }

    fn go_back(self: &Rc<Self>) {
        let last = self.before.borrow_mut().pop();
        if let Some(n) = last {
            self.show(n, false);
        }
    }

    /// What a link on a page does.
    fn follow(self: &Rc<Self>, to: &str) {
        let Some((kind, name)) = to.split_once(':') else { return };
        match kind {
            "page" => {
                self.go_to(name);
            }
            "part" => {
                self.go_to(&format!("part-{name}"));
            }
            "setting" => {
                let _ = Command::new("iterum-settings").arg(name).spawn();
            }
            "open" => {
                if let Some(a) = gio::AppInfo::all().into_iter().find(|a| a.id().is_some_and(|i| i.trim_end_matches(".desktop") == name)) {
                    let _ = a.launch(&[], gio::AppLaunchContext::NONE);
                }
            }
            "https" => gtk::UriLauncher::new(to).launch(Some(&self.window), gio::Cancellable::NONE, |_| ()),
            _ => {}
        }
    }

    fn column() -> gtk::Box {
        let b = gtk::Box::builder()
            .hexpand(true)
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_start(20)
            .margin_end(20)
            .margin_bottom(28)
            .margin_top(4)
            .build();
        b.add_css_class("page");
        b
    }

    fn show(self: &Rc<Self>, n: usize, remember: bool) {
        if remember && self.now.get() != n {
            self.before.borrow_mut().push(self.now.get());
        }
        self.now.set(n);
        self.searching.set(false);
        // The box tells of it a moment later, and then there is nothing to do any more.
        self.find.set_text("");
        let column = Self::column();
        let me = Rc::downgrade(self);
        let link: Rc<dyn Fn(&str)> = Rc::new(move |to| {
            if let Some(me) = me.upgrade() {
                me.follow(to);
            }
        });
        let pages = self.pages.borrow();
        let Some(p) = pages.get(n) else { return };
        for b in &p.blocks {
            column.append(&text::widget(b, &link));
        }
        self.title.set_label(&p.title);
        self.back.set_visible(!self.before.borrow().is_empty());
        self.body.set_child(Some(&column));
        self.body.vadjustment().set_value(0.0);
        let row = self.rows.borrow().iter().position(|r| *r == n);
        drop(pages);
        self.side.select_row(row.and_then(|i| self.side.row_at_index(i as i32)).as_ref());
    }

    fn search(self: &Rc<Self>, words: &str) {
        if words.trim().is_empty() {
            if self.searching.get() {
                self.show(self.now.get(), false);
            }
            return;
        }
        self.searching.set(true);
        self.side.select_row(gtk::ListBoxRow::NONE);
        let pages = self.pages.borrow();
        let hits = book::find(&pages, words);
        self.title.set_label(&tr("Search"));
        let column = Self::column();
        if hits.is_empty() {
            column.append(&gtk::Label::builder().label(tr("Nothing found")).xalign(0.0).build());
        }
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("card");
        list.add_css_class("hits");
        list.update_property(&[Property::Label(&tr("Results"))]);
        let mut to = Vec::new();
        for h in &hits {
            let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let title = &pages[h.page].title;
            let head = gtk::Label::builder()
                .label(if h.head.is_empty() { title.clone() } else { format!("{title}: {}", h.head) })
                .xalign(0.0)
                .wrap(true)
                .build();
            head.add_css_class("what");
            b.append(&head);
            let w = gtk::Label::builder().label(&h.words).xalign(0.0).wrap(true).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).build();
            w.add_css_class("where");
            w.set_tooltip_text(Some(&h.words));
            b.append(&w);
            let r = gtk::ListBoxRow::builder().child(&b).build();
            r.update_property(&[Property::Label(&head.label())]);
            list.append(&r);
            to.push(h.page);
        }
        list.set_visible(!hits.is_empty());
        let me = Rc::downgrade(self);
        list.connect_row_activated(move |_, r| {
            if let (Some(me), Some(n)) = (me.upgrade(), to.get(r.index() as usize)) {
                me.show(*n, true);
            }
        });
        column.append(&list);
        self.body.set_child(Some(&column));
        self.body.vadjustment().set_value(0.0);
    }
}

/// Names that fit into the list at the side.
fn short(id: &str, title: &str) -> String {
    match id {
        "from-windows" => tr("From Windows"),
        "from-mac" => tr("From a Mac"),
        "from-linux" => tr("From Linux"),
        "programs" => tr("Programs"),
        "windows" => tr("Windows"),
        "safety" => tr("Safety"),
        "trouble" => tr("Trouble"),
        "look" => tr("Look"),
        "reference" => tr("All settings"),
        _ => title.to_string(),
    }
}
