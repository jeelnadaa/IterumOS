// SPDX-License-Identifier: GPL-3.0-or-later
//! The shell: everything around the windows. Taskbar, Dock, menus, search,
//! window switcher, notifications.
//!
//! It is one program, so its parts share memory and open at once. It talks to
//! the compositor over the control socket. If it crashes, windows stay open and
//! `iterum-session` starts it again.

mod adapt;
mod add;
mod addons;
mod apps;
mod bar;
mod cheat;
mod clip;
mod desk;
mod dock;
mod drawing;
mod dress;
mod drives;
mod edit;
mod inside;
mod keys;
mod kuroko;
mod memory;
mod menubar;
mod notify;
mod panel;
mod permit;
mod pull;
mod quick;
mod reader;
mod receive;
mod record;
mod remote;
mod safe;
mod search;
mod shot;
mod small;
mod sound;
mod start;
mod status;
mod strip;
mod style;
mod switcher;
mod time_left;
mod tour;
mod tray;
mod typing;
mod using;
mod weather;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*};
use iterum_components::{Action, DesktopClock, DesktopStrip, Dock, MenuBar, ScreenChoice, Taskbar};
use iterum_ipc::Do;
use iterum_schema::Choice;
use iterum_ui::Live;

use desk::Desk;

/// What every part can use.
pub struct Shell {
    pub app: gtk::Application,
    pub live: Live,
    pub desk: Rc<Desk>,
    pub apps: apps::Apps,
    pub status: Rc<status::Status>,
    pub notes: Rc<notify::Notes>,
    permits: Rc<permit::Permits>,
    pub tray: Rc<tray::Tray>,
    pub sky: Rc<weather::Sky>,
    bars: RefCell<Vec<Box<dyn panel::Part>>>,
    pub start: Rc<start::Start>,
    pub search: Rc<search::Search>,
    pub quick: Rc<quick::Quick>,
    pub switcher: Rc<switcher::Switcher>,
    pub small: small::Small,
    pub clip: Rc<clip::Clip>,
}

thread_local! {
    static SHELL: OnceCell<Rc<Shell>> = const { OnceCell::new() };
}

/// The one shell. Only valid once it has started, which is before any window exists.
pub fn shell() -> Rc<Shell> {
    SHELL.with(|s| s.get().expect("the shell has started").clone())
}

fn main() -> glib::ExitCode {
    iterum_ui::alone::start(true);
    // The portal is for programs in a sandbox. Only asking it for settings would start it, and the bar knows them
    // better. That saves 24 MB until a program really needs it.
    gtk::disable_portals();
    let app = gtk::Application::builder().application_id("org.iterum.Shell").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|app| {
        let live = iterum_ui::start("org.iterum.Shell");
        iterum_ui::theme::install(&live);
        style::install(&live);
        let desk = match Desk::connect() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("The shell needs the IterumOS compositor: {e}");
                std::process::exit(1);
            }
        };
        let shell = Rc::new(Shell {
            app: app.clone(),
            apps: apps::Apps::new(),
            status: status::Status::new(),
            notes: notify::Notes::new(&live),
            permits: permit::Permits::new(app),
            tray: tray::Tray::new(),
            sky: Rc::default(),
            bars: RefCell::default(),
            start: start::Start::new(app, &live),
            search: search::Search::new(app),
            quick: quick::Quick::new(app),
            switcher: switcher::Switcher::new(app),
            small: small::Small::new(app),
            clip: Rc::default(),
            live,
            desk,
        });
        let _ = SHELL.with(|s| s.set(shell.clone()));
        shell.begin();
    });
    app.connect_activate(|_| {});
    let _alive = app.hold();
    app.run()
}

impl Shell {
    fn begin(self: &Rc<Self>) {
        // What a program only tried out and left behind when it ended isn't wanted by anybody.
        self.live.end_left_preview();
        let (me, looks) = (self.clone(), Rc::new(Cell::new(false)));
        std::mem::forget(self.live.on_change(move |_| {
            // Only while something is tried out. Otherwise nothing here may wake the PC.
            if !me.live.with(iterum_config::Config::is_preview) || looks.replace(true) {
                return;
            }
            let (me, looks) = (me.clone(), looks.clone());
            glib::timeout_add_seconds_local(3, move || {
                me.live.end_left_preview();
                if me.live.with(iterum_config::Config::is_preview) {
                    return glib::ControlFlow::Continue;
                }
                looks.set(false);
                glib::ControlFlow::Break
            });
        }));
        self.make_bars();
        let me = self.clone();
        std::mem::forget(self.live.on_change(move |changed| {
            if changed.iter().any(|c| {
                ["taskbar", "dock", "menu-bar", "theme", "title-bar", "desktop-frame", "desktop-strip", "desktop-clock", "addons"]
                    .contains(c)
            }) {
                me.make_bars();
            }
            if changed.contains(&"start-menu") || changed.contains(&"taskbar") {
                me.start.rebuild();
            }
        }));
        sound::follow_settings();
        drives::start();
        receive::start();
        typing::start();
        remote::start();
        kuroko::start();
        time_left::start();
        using::start();
        reader::start();
        addons::start();
        memory::start();
        if let Some(monitors) = gdk::Display::default().map(|d| d.monitors()) {
            let me = self.clone();
            monitors.connect_items_changed(move |_, _, _, _| {
                let me = me.clone();
                // The compositor may still be placing the new screen.
                glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || me.make_bars());
            });
        }
        // Installing or removing a program changes the menu and the pins.
        let me = self.clone();
        self.apps.on_change(move || {
            me.apps.forget();
            me.start.rebuild();
            me.make_bars();
        });
        let me = self.clone();
        self.desk.on_action(move |d| me.act(d));
        let clip = self.clip.clone();
        self.desk.on_clipboard(move |types| clip.changed(types));
        self.status.start();
        self.notes.start(&self.app);
        safe::start();
        self.permits.start();
        self.tray.start();
        self.sky.start();
        self.search.warm_up();
        self.start.warm_up();
        self.small.first_start();
        // The desktop is there first. Other programs start later anyway.
        glib::timeout_add_local_once(std::time::Duration::from_millis(400), dress::start);
        glib::timeout_add_local_once(std::time::Duration::from_millis(1200), adapt::start);
    }

    /// Taskbar, Dock and menu bar on each screen, as the settings say.
    fn make_bars(self: &Rc<Self>) {
        for b in self.bars.borrow_mut().drain(..) {
            b.close();
        }
        let Some(display) = gdk::Display::default() else { return };
        let main = self.desk.state().screens.iter().find(|s| s.main).map(|s| s.name.clone());
        let (taskbar, dock, menu) = (self.live.get::<Taskbar>(), self.live.get::<Dock>(), self.live.get::<MenuBar>());
        let (strip, clock) = (self.live.get::<DesktopStrip>(), self.live.get::<DesktopClock>());
        let frame = style::frame_of(&self.live).map_or(0, |(f, _)| f.size as i32);
        let monitors = display.monitors();
        let mut bars: Vec<Box<dyn panel::Part>> = Vec::new();
        for m in (0..monitors.n_items()).filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>()) {
            let name = m.connector().map(|c| c.to_string());
            let first = name == main || monitors.n_items() == 1;
            if menu.enabled {
                bars.push(Box::new(menubar::MenuBarWindow::new(&self.app, &m, &menu)));
            }
            if taskbar.enabled && (first || taskbar.screens == ScreenChoice::All) {
                bars.push(Box::new(bar::Bar::new(&self.app, &m, &taskbar)));
            }
            if strip.enabled {
                bars.push(Box::new(strip::Strip::new(
                    &self.app,
                    &m,
                    &strip,
                    if taskbar.enabled { taskbar.position } else { iterum_components::Edge::Left },
                    frame,
                )));
            }
            if clock.enabled && first {
                bars.push(Box::new(strip::Clock::new(&self.app, &m, &clock)));
            }
            if first {
                bars.extend(addons::on_desktop(&self.app, &m, &self.live.get()));
            }
            if dock.enabled && first {
                bars.push(Box::new(dock::DockWindow::new(&self.app, &m, &dock)));
            }
        }
        *self.bars.borrow_mut() = bars;
    }

    pub fn toggle_bars(&self) {
        for b in self.bars.borrow().iter() {
            b.toggle();
        }
    }

    /// What is closest on the bar of a screen to this share of its length, and whether the place is behind it.
    pub fn slot_on_bar(&self, screen: &str, at: f64) -> Option<(iterum_components::BarItem, bool)> {
        let bars = self.bars.borrow();
        let here = bars.iter().filter(|b| panel::screen_of(b.window()).is_none_or(|s| s == screen));
        let items = here.map(|b| b.items()).find(|i| !i.is_empty())?;
        let near = items.iter().min_by(|a, b| (a.1 - at).abs().total_cmp(&(b.1 - at).abs()))?;
        Some((near.0, at > near.1))
    }

    pub fn pointer_on_bar(&self) -> bool {
        self.bars.borrow().iter().any(|b| b.window().state_flags().contains(gtk::StateFlags::PRELIGHT))
    }

    /// Something a shortcut, a gesture or a command asked for.
    pub fn act(self: &Rc<Self>, d: &Do) {
        let Some(action) = Action::parse(&d.action) else { return };
        match action {
            Action::StartMenu => self.start.toggle(false),
            Action::AppGrid => self.start.toggle(true),
            Action::Search => self.search.toggle(),
            Action::QuickSettings => self.quick.toggle(),
            Action::NotificationCenter => self.notes.toggle_center(),
            Action::Settings => self.open_settings(&d.to),
            Action::OpenPinned => self.open_pinned(&d.to),
            Action::ToggleDock => self.toggle_bars(),
            Action::VolumeUp => self.status.change_volume(5),
            Action::VolumeDown => self.status.change_volume(-5),
            Action::VolumeMute => self.status.toggle_mute(false),
            Action::MicrophoneMute => self.status.toggle_mute(true),
            Action::BrightnessUp => self.status.change_brightness(10),
            Action::BrightnessDown => self.status.change_brightness(-10),
            Action::MediaPlay | Action::MediaNext | Action::MediaPrevious => self.status.media(action),
            Action::Screenshot => shot::take(&d.to, d.window),
            Action::Overview | Action::AppOverview => self.switcher.overview(action == Action::AppOverview),
            _ => self.small.act(action, d),
        }
    }

    pub fn open_settings(&self, page: &str) {
        let mut c = iterum_ui::alone::command("iterum-settings");
        if !page.is_empty() {
            c.arg(page);
        }
        apps::spawn(c);
    }

    /// The look of one program only.
    pub fn open_settings_for(&self, app: &str) {
        let mut c = iterum_ui::alone::command("iterum-settings");
        c.args(["look", "--app", app]);
        apps::spawn(c);
    }

    fn open_pinned(self: &Rc<Self>, to: &str) {
        let pins = if self.live.get::<Taskbar>().enabled { self.live.get::<Taskbar>().pins } else { self.live.get::<Dock>().pins };
        if let Some(p) = to.parse::<usize>().ok().and_then(|n| pins.get(n.wrapping_sub(1)).cloned()) {
            self.click_app(&p);
        }
    }

    /// What a click on a program's button does: open, show, or minimize.
    pub fn click_app(&self, id: &str) {
        let state = self.desk.fresh();
        let mine: Vec<_> = state.windows.iter().filter(|w| self.apps.same(&w.app, id)).collect();
        match mine.as_slice() {
            [] => self.apps.launch(id),
            [one] if state.focused == Some(one.id) && one.visible => self.desk.do_on("minimize", one.id),
            [one] => self.desk.do_on("focus", one.id),
            // Several: go through them, the one used longest ago first after the current.
            many => {
                let next = if many.iter().any(|w| state.focused == Some(w.id)) {
                    many.iter().min_by_key(|w| w.used)
                } else {
                    many.iter().max_by_key(|w| w.used)
                };
                if let Some(w) = next {
                    self.desk.do_on("focus", w.id);
                }
            }
        }
    }
}
