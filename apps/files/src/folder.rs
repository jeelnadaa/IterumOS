// SPDX-License-Identifier: GPL-3.0-or-later
//! What is in a folder, kept up to date.
//!
//! GTK has a list like this (`GtkDirectoryList`), but in GTK 4.20 it stops
//! noticing anything once a file appears and disappears quickly, as with every
//! download in a browser. `tests/desktop/test_apps.py` covers that case.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk::{gio, glib, prelude::*};

use crate::item;

type Told = Box<dyn Fn(&Folder)>;

pub struct Folder {
    pub store: gio::ListStore,
    file: RefCell<Option<gio::File>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    loading: Cell<bool>,
    error: RefCell<Option<glib::Error>>,
    /// Counts folders, so a slow answer for an old one is thrown away.
    round: Cell<u32>,
    changed: RefCell<Vec<gio::File>>,
    loaded: RefCell<Option<Told>>,
}

fn keep(i: &gio::FileInfo, f: &gio::File) -> glib::Object {
    i.set_attribute_object("standard::file", f);
    i.clone().upcast()
}

impl Folder {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            store: gio::ListStore::new::<gio::FileInfo>(),
            file: RefCell::default(),
            monitor: RefCell::default(),
            loading: Cell::new(false),
            error: RefCell::default(),
            round: Cell::new(0),
            changed: RefCell::default(),
            loaded: RefCell::default(),
        })
    }

    /// Runs when everything is there, or when it failed.
    pub fn on_loaded(&self, f: impl Fn(&Self) + 'static) {
        *self.loaded.borrow_mut() = Some(Box::new(f));
    }

    pub fn is_loading(&self) -> bool {
        self.loading.get()
    }

    pub fn error(&self) -> Option<glib::Error> {
        self.error.borrow().clone()
    }

    pub fn open(self: &Rc<Self>, folder: &gio::File) {
        let round = self.round.get() + 1;
        self.round.set(round);
        self.store.remove_all();
        self.changed.borrow_mut().clear();
        self.error.replace(None);
        self.loading.set(true);
        self.file.replace(Some(folder.clone()));
        if let Some(m) = self.monitor.take() {
            m.cancel();
        }
        // Watching starts first, so nothing is missed between reading and watching.
        if let Ok(m) = folder.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
            m.set_rate_limit(100);
            let weak = Rc::downgrade(self);
            m.connect_changed(move |_, a, b, _| {
                if let Some(me) = weak.upgrade() {
                    me.note(a);
                    if let Some(b) = b {
                        me.note(b);
                    }
                }
            });
            self.monitor.replace(Some(m));
        }
        let (me, folder) = (self.clone(), folder.clone());
        glib::spawn_future_local(async move {
            let result = me.read(&folder, round).await;
            if me.round.get() != round {
                return;
            }
            me.loading.set(false);
            me.error.replace(result.err());
            if let Some(f) = me.loaded.borrow().as_ref() {
                f(&me);
            }
            // Changes that came meanwhile.
            me.catch_up();
        });
    }

    async fn read(&self, folder: &gio::File, round: u32) -> Result<(), glib::Error> {
        let all = folder.enumerate_children_future(item::LOOK, gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await?;
        loop {
            // The first rows show at once, also in a folder with thousands of files.
            let some = all.next_files_future(if self.store.n_items() == 0 { 100 } else { 1000 }, glib::Priority::DEFAULT).await?;
            if some.is_empty() || self.round.get() != round {
                return Ok(());
            }
            let new: Vec<glib::Object> = some.iter().map(|i| keep(i, &folder.child(i.name()))).collect();
            self.store.extend_from_slice(&new);
        }
    }

    fn note(self: &Rc<Self>, f: &gio::File) {
        let first = self.changed.borrow().is_empty();
        if self.changed.borrow().iter().any(|c| c.equal(f)) {
            return;
        }
        self.changed.borrow_mut().push(f.clone());
        if first {
            let weak = Rc::downgrade(self);
            // Unpacking an archive makes hundreds of changes. They are looked at together.
            glib::timeout_add_local_once(Duration::from_millis(60), move || {
                if let Some(me) = weak.upgrade() {
                    me.catch_up();
                }
            });
        }
    }

    fn catch_up(self: &Rc<Self>) {
        if self.loading.get() || self.changed.borrow().is_empty() {
            return;
        }
        let (me, round) = (self.clone(), self.round.get());
        let files = self.changed.take();
        glib::spawn_future_local(async move {
            let Some(folder) = me.file.borrow().clone() else { return };
            let mut news: Vec<(gio::File, Option<gio::FileInfo>)> = Vec::new();
            for f in files {
                if f.equal(&folder) || f.parent().is_none_or(|p| !p.equal(&folder)) {
                    continue;
                }
                let i = f.query_info_future(item::LOOK, gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await;
                news.push((f, i.ok()));
            }
            if me.round.get() == round {
                me.apply(news);
            }
        });
    }

    fn apply(&self, news: Vec<(gio::File, Option<gio::FileInfo>)>) {
        let mut at: HashMap<glib::GString, u32> = HashMap::new();
        for n in 0..self.store.n_items() {
            if let Some(i) = self.store.item(n).as_ref().and_then(item::info) {
                at.insert(item::file(&i).uri(), n);
            }
        }
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        for (f, i) in news {
            match (at.get(&f.uri()), i) {
                (Some(n), Some(i)) => self.store.splice(*n, 1, &[keep(&i, &f)]),
                (Some(n), None) => gone.push(*n),
                (None, Some(i)) => new.push(keep(&i, &f)),
                (None, None) => {}
            }
        }
        // From the end, so the other numbers stay right.
        gone.sort_unstable();
        for n in gone.into_iter().rev() {
            self.store.remove(n);
        }
        self.store.extend_from_slice(&new);
    }
}
