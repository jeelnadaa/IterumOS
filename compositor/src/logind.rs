// SPDX-License-Identifier: GPL-3.0-or-later
//! Listens to the system's own word for locking (`loginctl lock-session`), and tells it whether the screen is locked.
//! A child's time and other programs count on it.

use gio::prelude::*;
use smithay::reexports::calloop::channel;

use crate::state::State;

const NAME: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";

fn bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()
}

fn session(bus: &gio::DBusConnection) -> Option<String> {
    let args = (std::process::id(),).to_variant();
    let (path, manager) = ("/org/freedesktop/login1", "org.freedesktop.login1.Manager");
    let r = bus.call_sync(
        Some(NAME),
        path,
        manager,
        "GetSessionByPID",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
    );
    r.ok()?.child_value(0).str().map(Into::into)
}

impl State {
    pub fn follow_logind(&mut self) {
        let (tell, told) = channel::channel();
        let _ = self.handle.insert_source(told, |e, _, state| {
            if let channel::Event::Msg(()) = e {
                state.start_lock();
            }
        });
        // It waits in a thread of its own. Without a system bus it ends at once.
        std::thread::spawn(move || {
            let context = glib::MainContext::new();
            let _ = context.with_thread_default(|| {
                let Some(bus) = bus() else { return };
                let Some(path) = session(&bus) else { return };
                let _heard = bus.subscribe_to_signal(
                    Some(NAME),
                    Some(SESSION),
                    Some("Lock"),
                    Some(&path),
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |_| {
                        let _ = tell.send(());
                    },
                );
                glib::MainLoop::new(Some(&context), false).run();
            });
        });
    }

    /// Says it to the system. It may be slow to answer, and nobody here waits for it.
    pub fn tell_locked(&self) {
        if !matches!(self.backend, crate::backend::Backend::Screen(_)) {
            return;
        }
        let on = self.lock.active;
        std::thread::spawn(move || {
            let Some(bus) = bus() else { return };
            let Some(path) = session(&bus) else { return };
            let args = (on,).to_variant();
            let _ = bus.call_sync(
                Some(NAME),
                &path,
                SESSION,
                "SetLockedHint",
                Some(&args),
                None,
                gio::DBusCallFlags::NONE,
                3000,
                gio::Cancellable::NONE,
            );
        });
    }
}
