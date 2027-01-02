// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings that stay current while a program runs.

use std::cell::{Cell, RefCell};
use std::os::fd::{AsFd, AsRawFd};
use std::rc::{Rc, Weak};

use gtk::glib;
use iterum_config::{Change, Config, Error, Watcher};
use iterum_schema::{Component, Value};

type Listener = Rc<dyn Fn(&[&'static str])>;

struct Inner {
    config: RefCell<Config>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: Cell<u64>,
}

#[derive(Clone)]
pub struct Live(Rc<Inner>);

/// Stops listening when dropped.
pub struct Listening(u64, Weak<Inner>);

impl Drop for Listening {
    fn drop(&mut self) {
        if let Some(inner) = self.1.upgrade() {
            // What it holds can be a widget with listeners of its own, so it is let go after the list.
            let gone = {
                let mut all = inner.listeners.borrow_mut();
                all.iter().position(|(id, _)| *id == self.0).map(|i| all.remove(i))
            };
            drop(gone);
        }
    }
}

impl Live {
    pub fn start() -> Self {
        Self::following(iterum_components::load_watched(None))
    }

    /// With what the user chose only for this program.
    pub fn start_for(app: &str) -> Self {
        Self::following(iterum_components::load_watched(Some(app)))
    }

    /// From now on this shows and changes the settings of one design or one program.
    pub fn set_scope(&self, scope: iterum_config::Scope) {
        self.0.config.borrow_mut().set_scope(scope);
        self.tell();
    }

    pub fn scope(&self) -> iterum_config::Scope {
        self.with(|c| c.scope().clone())
    }

    fn following((config, watcher): (Config, std::io::Result<Watcher>)) -> Self {
        let live = Self(Rc::new(Inner { config: RefCell::new(config), listeners: RefCell::default(), next: Cell::new(0) }));
        match watcher {
            Ok(watcher) => {
                let weak = Rc::downgrade(&live.0);
                glib_unix::unix_fd_add_local(watcher.as_fd().as_raw_fd(), glib::IOCondition::IN, move |_, _| {
                    let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
                    if watcher.changed() {
                        inner.config.borrow_mut().reload();
                        Live(inner).tell();
                    }
                    glib::ControlFlow::Continue
                });
            }
            // Settings still work, they just don't follow edits by hand.
            Err(e) => eprintln!("Can't watch the config folder: {e}"),
        }
        live
    }

    /// For who looks once a minute: reads the CSS again when day became night and it says something about that.
    pub fn follow_daylight(&self) {
        if self.with(Config::is_late) {
            self.0.config.borrow_mut().reload();
            self.tell();
        }
    }

    pub fn get<C: Component>(&self) -> C {
        self.0.config.borrow().get()
    }

    pub fn with<T>(&self, f: impl FnOnce(&Config) -> T) -> T {
        f(&self.0.config.borrow())
    }

    pub fn value(&self, component: &str, key: &str) -> Value {
        self.with(|c| c.values(component).and_then(|v| v.get(key)).cloned()).unwrap_or(Value::None)
    }

    /// Changes one setting. `None` goes back to the theme's value.
    pub fn set(&self, component: &str, key: &str, value: Option<Value>) -> Result<(), Error> {
        self.act(|c| c.set(component, key, value))
    }

    pub fn apply(&self, title: &str, changes: &[Change]) -> Result<(), Error> {
        self.act(|c| c.apply(title, changes))
    }

    /// Something that takes more than one step.
    pub fn change<T, E>(&self, f: impl FnOnce(&mut Config) -> Result<T, E>) -> Result<T, E> {
        self.act(f)
    }

    /// Shows some values without choosing them. See `try_on`.
    pub fn preview(&self, changes: &[Change]) -> Result<(), Error> {
        self.act(|c| c.preview(changes))
    }

    pub fn end_preview(&self) {
        if self.with(Config::is_preview) {
            self.0.config.borrow_mut().end_preview();
            self.tell();
        }
    }

    /// When the program that showed something has ended without taking it back.
    pub fn end_left_preview(&self) {
        if self.with(|c| c.is_preview() && c.preview_is_left()) {
            self.end_preview();
        }
    }

    pub fn undo(&self) -> Result<String, Error> {
        self.act(Config::undo)
    }

    pub fn redo(&self) -> Result<String, Error> {
        self.act(Config::redo)
    }

    fn act<T, E>(&self, f: impl FnOnce(&mut Config) -> Result<T, E>) -> Result<T, E> {
        let result = f(&mut self.0.config.borrow_mut());
        self.tell();
        result
    }

    fn tell(&self) {
        let changed = self.0.config.borrow_mut().take_changed();
        let listeners: Vec<Listener> = self.0.listeners.borrow().iter().map(|(_, l)| l.clone()).collect();
        for l in listeners {
            l(&changed);
        }
    }

    /// Runs `f` after every reload, with the names of the components that
    /// changed. The list is empty when only the mistakes in the files changed.
    #[must_use = "listening stops when this is dropped"]
    pub fn on_change(&self, f: impl Fn(&[&'static str]) + 'static) -> Listening {
        let id = self.0.next.replace(self.0.next.get() + 1);
        self.0.listeners.borrow_mut().push((id, Rc::new(f)));
        Listening(id, Rc::downgrade(&self.0))
    }

    /// Like [`Live::on_change`], for as long as the widget exists.
    pub fn follow(&self, widget: &impl gtk::prelude::IsA<gtk::Widget>, f: impl Fn(&[&'static str]) + 'static) {
        use gtk::prelude::*;
        let guard = RefCell::new(Some(self.on_change(f)));
        widget.as_ref().connect_destroy(move |_| drop(guard.borrow_mut().take()));
    }
}
