// SPDX-License-Identifier: GPL-3.0-or-later
//! Task Manager. Everything here is also in `iterumctl`: `load`, `processes`, `end`, `startup`.

mod graph;
mod list;
mod pages;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_components::TaskManager;
use iterum_system::load::{Load, Sample};
use iterum_ui::fold::{Fold, Room};
use iterum_ui::{Live, tr};

pub const APP: &str = "org.iterum.TaskManager";

const CSS: &str = "
.numbers { font-feature-settings: 'tnum'; }
columnview.programs { background: transparent; }
columnview.programs > listview > row { padding: 0; }
columnview.programs cell { padding: 5px 10px; }
columnview.programs > header button { padding: 6px 10px; }
.warm { background: alpha(@it_accent, 0.14); }
.hot { background: alpha(@it_accent, 0.34); }
.big { font-size: 1.9em; font-weight: 300; }
.meter { padding: 14px; }
";

type Listener = Rc<dyn Fn(&Load)>;

pub struct App {
    pub live: Live,
    pub window: gtk::ApplicationWindow,
    listeners: RefCell<Vec<Listener>>,
    last: RefCell<Sample>,
    busy: Cell<bool>,
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).build();
    app.connect_startup(|app| {
        app.set_accels_for_action("window.close", &["<Ctrl>w"]);
        app.set_accels_for_action("win.end", &["Delete"]);
        app.set_accels_for_action("win.find", &["<Ctrl>f"]);
    });
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        let live = iterum_ui::start(APP);
        iterum_ui::theme::install(&live);
        let p = gtk::CssProvider::new();
        p.load_from_string(CSS);
        if let Some(d) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        }
        open(app, live);
    });
    app.run()
}

fn open(app: &gtk::Application, live: Live) {
    let window =
        gtk::ApplicationWindow::builder().application(app).title(tr("Task Manager")).default_width(860).default_height(620).build();
    let me = Rc::new(App { live, window, listeners: RefCell::default(), last: RefCell::new(Sample::take()), busy: Cell::new(false) });
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(120).hexpand(true).build();
    for (name, title, page) in [
        ("programs", tr("Programs"), list::page(&me)),
        ("performance", tr("Performance"), pages::performance(&me)),
        ("startup", tr("Startup"), pages::startup(&me)),
    ] {
        stack.add_titled(&page, Some(name), &title);
    }
    let pages = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
    pages.add_css_class("sidebar");
    pages.update_property(&[Property::Label(&tr("Pages"))]);
    let names = [
        ("programs", "view-list-symbolic"),
        ("performance", "utilities-system-monitor-symbolic"),
        ("startup", "media-playback-start-symbolic"),
    ];
    let title = iterum_ui::head::title("");
    for (name, icon) in names {
        let words = stack.child_by_name(name).map(|c| stack.page(&c).title().unwrap_or_default()).unwrap_or_default();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.append(&gtk::Image::builder().icon_name(icon).pixel_size(16).build());
        line.append(&gtk::Label::builder().label(words.as_str()).xalign(0.0).build());
        let r = gtk::ListBoxRow::builder().child(&line).build();
        r.update_property(&[Property::Label(&words)]);
        pages.append(&r);
    }
    let (s, t) = (stack.clone(), title.clone());
    pages.connect_row_selected(move |_, r| {
        if let Some((name, _)) = r.and_then(|r| names.get(r.index() as usize)) {
            s.set_visible_child_name(name);
            t.set_label(&s.visible_child().and_then(|c| s.page(&c).title()).unwrap_or_default());
        }
    });
    pages.select_row(pages.row_at_index(0).as_ref());
    let side = gtk::Box::new(gtk::Orientation::Vertical, 0);
    side.add_css_class("side");
    side.append(&iterum_ui::head::side_top());
    side.append(&pages);
    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    right.append(&iterum_ui::head::row(&title));
    stack.set_vexpand(true);
    right.append(&stack);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.append(&side);
    row.append(&right);
    let (s, programs) = (side.clone(), stack.child_by_name("programs"));
    me.window.set_child(Some(&Fold::new(&row, move |room| {
        s.set_width_request(if room < Room::Plenty { 46 } else { 190 });
        iterum_ui::fold::only_signs(&pages, room < Room::Plenty);
        if let Some(p) = &programs {
            list::columns(
                p,
                match room {
                    Room::Plenty => 4,
                    Room::Some => 3,
                    Room::Little => 2,
                },
            );
        }
    })));
    // The window keeps the rest alive until it closes.
    let keep = RefCell::new(Some(me.clone()));
    me.window.connect_destroy(move |_| drop(keep.take()));
    me.window.present();
    // A first look soon, so the numbers don't stay empty for a whole second.
    tick(&me, 250);
}

/// Measures again and again. Nothing is measured while the window is hidden.
fn tick(me: &Rc<App>, wait: u64) {
    let weak = Rc::downgrade(me);
    glib::timeout_add_local_once(Duration::from_millis(wait), move || {
        let Some(me) = weak.upgrade() else { return };
        if me.window.is_visible() && !me.window.is_suspended() && !me.busy.replace(true) {
            let m = me.clone();
            glib::spawn_future_local(async move {
                // Reading hundreds of files takes some milliseconds, which would make scrolling stutter.
                if let Ok(now) = gio::spawn_blocking(Sample::take).await {
                    let load = now.since(&m.last.borrow());
                    m.last.replace(now);
                    let all: Vec<_> = m.listeners.borrow().clone();
                    for l in all {
                        l(&load);
                    }
                }
                m.busy.set(false);
            });
        }
        tick(&me, u64::from(me.live.get::<TaskManager>().interval));
    });
}

impl App {
    pub fn on_load(&self, f: impl Fn(&Load) + 'static) {
        self.listeners.borrow_mut().push(Rc::new(f));
    }

    pub fn tell(&self, message: &str, detail: &str) {
        gtk::AlertDialog::builder().modal(true).message(message).detail(detail).build().show(Some(&self.window));
    }
}
