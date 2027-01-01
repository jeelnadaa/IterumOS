// SPDX-License-Identifier: GPL-3.0-or-later
//! For the parts that everything else depends on: the bar and the login screen. They have to come up even when a
//! service they would use never answers. GTK and GIO ask some of them at the very start and wait for up to half a
//! minute, and meanwhile nothing is drawn:
//!
//! * `org.a11y.Bus`, for screen readers.
//! * `gvfs`, for drives and for folders on the network. The login screen needs neither.
//!
//! So they are asked here first, all at once, but not for long. What doesn't answer is left out. That is chosen with
//! the environment, which has to be right before the program begins, so it starts itself once more. What it starts
//! later must not inherit this: use [`command`].

use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use gtk::{gio, glib, prelude::*};

const MARK: &str = "ITERUM_ALONE";
/// What is set here, and what is taken away again from everything that is started.
const OURS: [&str; 3] = [MARK, "GIO_USE_VFS", "GTK_A11Y"];
/// How long the service for screen readers may take. Usually it answers after a tenth of a second.
const PATIENCE: Duration = Duration::from_secs(3);
/// Somebody who can't see the screen is served worse by a bar that says nothing than by one that comes late.
const WITH_A_READER: Duration = Duration::from_secs(15);

/// Somebody who can be asked: name, path, interface and a question that changes nothing. They are those that GTK and
/// GIO ask themselves, so that an answer here means that they get one too.
struct Service(&'static str, &'static str, &'static str, &'static str);

const LISTENERS: Service = Service("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress");
const FOLDERS: Service = Service("org.gtk.vfs.Daemon", "/org/gtk/vfs/mounttracker", "org.gtk.vfs.MountTracker", "ListMountableInfo");
const NOTES: Service = Service("org.gtk.vfs.Metadata", "/org/gtk/vfs/metadata", "org.gtk.vfs.Metadata", "GetTreeFromDevice");
const DRIVES: Service = Service(
    "org.gtk.vfs.UDisks2VolumeMonitor",
    "/org/gtk/Private/RemoteVolumeMonitor",
    "org.gtk.Private.RemoteVolumeMonitor",
    "IsSupported",
);

impl Service {
    fn words(&self) -> Option<glib::Variant> {
        // The number of a device that doesn't exist.
        (self.0 == NOTES.0).then(|| (0_u32, 0_u32).to_variant())
    }

    /// Asks from a thread, because connecting to the bus has no time limit of its own. Says whether an answer came.
    fn ask(self) -> Receiver<bool> {
        let (tell, told) = channel();
        std::thread::spawn(move || {
            let answer = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|bus| {
                let most = WITH_A_READER.as_millis() as i32;
                bus.call_sync(
                    Some(self.0),
                    self.1,
                    self.2,
                    self.3,
                    self.words().as_ref(),
                    None,
                    gio::DBusCallFlags::NONE,
                    most,
                    gio::Cancellable::NONE,
                )
            });
            // An error is an answer too: GTK will get the same one, and at once.
            let _ = tell.send(!answer.is_err_and(|e| e.matches(gio::IOErrorEnum::TimedOut)));
        });
        told
    }
}

/// Call before anything of GTK. It returns in the program that may go on. `drives` is whether it shows them.
pub fn start(drives: bool) {
    if std::env::var_os(MARK).is_some() {
        return;
    }
    let Ok(me) = std::env::current_exe() else { return };
    let began = Instant::now();
    let listeners = LISTENERS.ask();
    let folders = if drives { vec![FOLDERS.ask(), NOTES.ask()] } else { vec![] };
    let answers = |r: &Receiver<bool>, most: Duration| r.recv_timeout(most.saturating_sub(began.elapsed())).unwrap_or(false);

    let mut c = Command::new(me);
    c.args(std::env::args_os().skip(1)).env(MARK, "1");
    if !drives || !folders.iter().all(|f| answers(f, PATIENCE)) {
        c.env("GIO_USE_VFS", "local");
    }
    let listens = answers(&listeners, PATIENCE)
        || (iterum_components::load().get::<iterum_components::ScreenReader>().enabled && answers(&listeners, WITH_A_READER));
    if !listens {
        eprintln!("The service for screen readers doesn't answer. This starts without it.");
        c.env("GTK_A11Y", "none");
    }
    // It only comes back when that didn't work. Then this one goes on as it is.
    eprintln!("This couldn't start itself again: {}", c.exec());
}

/// Runs `then` once drives can be asked for without waiting. If this runs without them, it begins again with them as
/// soon as their service answers.
pub fn when_drives_answer(then: impl FnOnce() + 'static) {
    let without = without("GIO_USE_VFS");
    glib::spawn_future_local(async move {
        let asked = if without { &[FOLDERS, NOTES][..] } else { &[DRIVES][..] };
        let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return then() };
        for s in asked {
            let most = 120_000;
            let r = bus.call_future(Some(s.0), s.1, s.2, s.3, s.words().as_ref(), None, gio::DBusCallFlags::NONE, most).await;
            if without && r.is_err_and(|e| e.matches(gio::IOErrorEnum::TimedOut)) {
                eprintln!("The service for drives doesn't answer. None are shown until the next login.");
                return;
            }
        }
        if without { begin_again() } else { then() }
    });
}

/// Whether something was left out here. It may also have been chosen by the user.
fn without(what: &str) -> bool {
    std::env::var_os(MARK).is_some() && std::env::var_os(what).is_some()
}

fn begin_again() {
    if let Ok(me) = std::env::current_exe() {
        let e = command(me).args(std::env::args_os().skip(1)).exec();
        eprintln!("This couldn't start itself again: {e}");
    }
}

/// For when a screen reader is switched on later: this may be running without it. It then begins again, and asks anew.
pub fn listen_again() {
    if without("GTK_A11Y") {
        begin_again();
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
