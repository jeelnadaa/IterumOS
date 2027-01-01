// SPDX-License-Identifier: GPL-3.0-or-later
//! Installed programs: names, icons, starting them, and which ones are used most.

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::{Command, Stdio};

use gio_unix::DesktopAppInfo;
use gtk::{gio, glib, prelude::*};

pub struct Apps {
    monitor: gio::AppInfoMonitor,
    /// Window names already looked up.
    known: RefCell<HashMap<String, Option<DesktopAppInfo>>>,
    /// How often each program was started.
    used: RefCell<HashMap<String, u32>>,
}

pub fn spawn(mut c: Command) {
    c.stdin(Stdio::null());
    iterum_ui::alone::clean(&mut c);
    match c.spawn() {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("{:?} didn't start: {e}", c.get_program()),
    }
}

fn short(id: &str) -> &str {
    id.trim_end_matches(".desktop")
}

/// Where programs keep what they remember, by the XDG rules.
pub fn state_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".local/state"))
}

fn store() -> std::path::PathBuf {
    state_dir().join("iterum/used-programs")
}

impl Apps {
    pub fn new() -> Self {
        let used = std::fs::read_to_string(store()).unwrap_or_default();
        let used = used.lines().filter_map(|l| l.split_once(' ').and_then(|(n, id)| Some((id.to_string(), n.parse().ok()?)))).collect();
        Self { monitor: gio::AppInfoMonitor::get(), known: RefCell::default(), used: RefCell::new(used) }
    }

    pub fn on_change(&self, f: impl Fn() + 'static) {
        self.monitor.connect_changed(move |_| f());
    }

    pub fn forget(&self) {
        self.known.borrow_mut().clear();
    }

    /// Everything that belongs in a menu, by name.
    pub fn all(&self) -> Vec<DesktopAppInfo> {
        let mut all: Vec<DesktopAppInfo> =
            gio::AppInfo::all().into_iter().filter(|a| a.should_show()).filter_map(|a| a.downcast().ok()).collect();
        all.sort_by_key(|a| a.name().to_lowercase());
        all
    }

    /// The program a window belongs to. Windows and menu entries often have slightly different names.
    pub fn find(&self, app: &str) -> Option<DesktopAppInfo> {
        if app.is_empty() {
            return None;
        }
        if let Some(k) = self.known.borrow().get(app) {
            return k.clone();
        }
        let id = short(app);
        let direct = [id.to_string(), id.to_lowercase(), id.to_lowercase().replace(' ', "-")]
            .iter()
            .find_map(|n| DesktopAppInfo::new(&format!("{n}.desktop")));
        let found = direct.or_else(|| {
            let all: Vec<DesktopAppInfo> = gio::AppInfo::all().into_iter().filter_map(|a| a.downcast().ok()).collect();
            let is = |a: &DesktopAppInfo, f: fn(&DesktopAppInfo) -> Option<String>| f(a).is_some_and(|n| n.eq_ignore_ascii_case(id));
            let hit = all.iter().find(|a| is(a, |a| a.startup_wm_class().map(Into::into)));
            let last = |a: &DesktopAppInfo| a.id().map(|i| short(&i).rsplit('.').next().unwrap_or("").to_string());
            hit.or_else(|| all.iter().find(|a| is(a, last)))
                .or_else(|| {
                    all.iter().find(|a| {
                        a.executable().is_some_and(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(id)))
                    })
                })
                .cloned()
        });
        self.known.borrow_mut().insert(app.into(), found.clone());
        found
    }

    pub fn id_of(&self, app: &str) -> String {
        self.find(app).and_then(|a| a.id()).map_or_else(|| app.to_string(), |i| short(&i).to_string())
    }

    pub fn same(&self, a: &str, b: &str) -> bool {
        a == b || self.id_of(a) == self.id_of(b)
    }

    pub fn name(&self, app: &str) -> String {
        self.find(app).map_or_else(|| if app.is_empty() { iterum_ui::tr("Program") } else { app.to_string() }, |a| a.name().into())
    }

    pub fn icon(&self, app: &str) -> gio::Icon {
        self.find(app).and_then(|a| a.icon()).unwrap_or_else(|| gio::ThemedIcon::from_names(&[app, "application-x-executable"]).upcast())
    }

    pub fn launch(&self, id: &str) {
        match self.find(id) {
            Some(a) => self.start(&a),
            None => eprintln!("There is no program called {id}"),
        }
    }

    pub fn start(&self, app: &DesktopAppInfo) {
        let context = iterum_ui::alone::launch_context();
        let plain = |line: std::path::PathBuf| {
            // `%U` and the like stand for files. There are none here.
            line.to_string_lossy().split_whitespace().filter(|w| !w.starts_with('%')).collect::<Vec<_>>().join(" ")
        };
        let own = app.id().zip(app.commandline()).and_then(|(id, line)| iterum_system::own_look::command(short(&id), &plain(line)));
        if app.boolean("Terminal") {
            // Programs without a window of their own need a terminal around them.
            if let Some(line) = app.commandline() {
                let line = plain(line);
                let mut c = iterum_ui::alone::command("iterum-terminal");
                c.args(["--", "sh", "-c", &line]);
                spawn(c);
            }
        } else if let Some(c) = own {
            spawn(c);
        } else if let Err(e) = app.launch(&[], Some(&context)) {
            eprintln!("{} didn't start: {e}", app.name());
        }
        if let Some(id) = app.id() {
            *self.used.borrow_mut().entry(short(&id).into()).or_default() += 1;
            let text: String = self.used.borrow().iter().map(|(id, n)| format!("{n} {id}\n")).collect();
            let _ = std::fs::create_dir_all(store().parent().unwrap_or(std::path::Path::new("/")));
            let _ = std::fs::write(store(), text);
        }
    }

    pub fn uses(&self, id: &str) -> u32 {
        self.used.borrow().get(short(id)).copied().unwrap_or(0)
    }
}
