// SPDX-License-Identifier: GPL-3.0-or-later
//! For the parts that everything else depends on: the bar and the login screen. They have to come up even when a
//! service they would use never answers. GTK and GIO ask two of them at the very start and wait for up to half a
//! minute, and meanwhile nothing is drawn:
//!
//! * `org.a11y.Bus`, for screen readers. It is asked here first, but not for long. Without it, GTK starts without.
//! * `gvfs`, for folders on the network. Neither part opens any, so it isn't loaded.
//!
//! Both are chosen with the environment, which has to be right before the program begins. So it starts itself once
//! more. What it starts later must not inherit this: use [`command`].

use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use gtk::{gio, glib, prelude::*};

const MARK: &str = "ITERUM_ALONE";
/// What is set here, and what is taken away again from everything that is started.
const OURS: [&str; 3] = [MARK, "GIO_USE_VFS", "GTK_A11Y"];
/// How long the service for screen readers may take. Usually it answers after a tenth of a second.
const PATIENCE: Duration = Duration::from_secs(3);
/// Somebody who can't see the screen is served worse by a bar that says nothing than by one that comes late.
const WITH_A_READER: Duration = Duration::from_secs(15);

/// Call before anything of GTK. It returns in the program that may go on.
pub fn start() {
    if std::env::var_os(MARK).is_some() {
        return;
    }
    let Ok(me) = std::env::current_exe() else { return };
    let mut c = Command::new(me);
    c.args(std::env::args_os().skip(1)).env(MARK, "1").env("GIO_USE_VFS", "local");
    if !screen_readers_can_listen() {
        eprintln!("The service for screen readers doesn't answer. This starts without it.");
        c.env("GTK_A11Y", "none");
    }
    // It only comes back when that didn't work. Then this one goes on as it is.
    eprintln!("This couldn't start itself again: {}", c.exec());
}

/// Asked from a thread, because connecting to the bus has no time limit of its own.
fn screen_readers_can_listen() -> bool {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|bus| {
            bus.call_sync(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                "org.a11y.Bus",
                "GetAddress",
                None,
                None,
                gio::DBusCallFlags::NONE,
                WITH_A_READER.as_millis() as i32,
                gio::Cancellable::NONE,
            )
        });
        // An error is an answer too: GTK will get the same one, and at once.
        let silent = answer.is_err_and(|e| e.matches(gio::IOErrorEnum::TimedOut));
        let _ = tell.send(!silent);
    });
    told.recv_timeout(PATIENCE)
        .or_else(|e| {
            let reads = iterum_components::load().get::<iterum_components::ScreenReader>().enabled;
            if reads { told.recv_timeout(WITH_A_READER - PATIENCE) } else { Err(e) }
        })
        .unwrap_or(false)
}

/// For when a screen reader is switched on later: this may be running without it. It then begins again, and asks anew.
pub fn listen_again() {
    if std::env::var_os(MARK).is_none() || std::env::var_os("GTK_A11Y").is_none() {
        return;
    }
    if let Ok(me) = std::env::current_exe() {
        let e = command(me).args(std::env::args_os().skip(1)).exec();
        eprintln!("This couldn't start itself again: {e}");
    }
}

/// A program to start, without what was only meant for this one.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    clean(&mut c);
    c
}

pub fn clean(c: &mut Command) {
    if std::env::var_os(MARK).is_some() {
        for v in OURS {
            c.env_remove(v);
        }
    }
}

/// The same for programs that GIO starts.
pub fn launch_context() -> gio::AppLaunchContext {
    let c = gtk::gdk::Display::default().map_or_else(gio::AppLaunchContext::new, |d| d.app_launch_context().upcast());
    if std::env::var_os(MARK).is_some() {
        OURS.iter().for_each(|v| c.unsetenv(v));
    }
    c
}

/// Starts a service of the session and waits for its answer without holding anything up. `then` runs in any case.
pub fn when_answered(
    name: &'static str,
    path: &'static str,
    interface: &'static str,
    question: &'static str,
    then: impl FnOnce() + 'static,
) {
    glib::spawn_future_local(async move {
        if let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await {
            let most = 120_000;
            let _ = bus.call_future(Some(name), path, interface, question, None, None, gio::DBusCallFlags::NONE, most).await;
        }
        then();
    });
}
