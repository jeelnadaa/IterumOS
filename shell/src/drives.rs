// SPDX-License-Identifier: GPL-3.0-or-later
//! Sticks, cards and disks that are plugged in are connected here, and a drive that is nearly full is told about.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gtk::{gio, glib, prelude::*};
use iterum_components::{Drives, PluggedIn};
use iterum_system::load::size;
use iterum_ui::tr;

use crate::shell;

pub struct Watch {
    monitor: gio::VolumeMonitor,
    /// Folders of drives that were told about. Once there is space again, they can be told about again.
    full: RefCell<HashSet<String>>,
}

pub fn start() {
    // Getting the list waits for two services that may only be starting, and the bar would stand still meanwhile. So
    // they are asked first without waiting, with the question that it would ask.
    iterum_ui::alone::when_answered(
        "org.gtk.vfs.UDisks2VolumeMonitor",
        "/org/gtk/Private/RemoteVolumeMonitor",
        "org.gtk.Private.RemoteVolumeMonitor",
        "IsSupported",
        watch,
    );
    glib::timeout_add_local_once(Duration::from_secs(12), better_driver);
    // A while after the login, so that it doesn't compete with starting, and then every quarter of an hour.
    glib::timeout_add_local_once(Duration::from_secs(180), back_up_if_due);
    glib::timeout_add_local(Duration::from_secs(900), || {
        back_up_if_due();
        glib::ControlFlow::Continue
    });
}

fn watch() {
    let me = Rc::new(Watch { monitor: gio::VolumeMonitor::get(), full: RefCell::default() });
    let w = me.clone();
    me.monitor.connect_volume_added(move |_, v| w.plugged_in(v, false));
    // Those that were there before the login, without a word.
    for v in me.monitor.volumes() {
        me.plugged_in(&v, true);
    }
    let w = me.clone();
    glib::timeout_add_local_once(Duration::from_secs(20), move || w.look_for_space());
    glib::timeout_add_local(Duration::from_secs(300), move || {
        me.look_for_space();
        glib::ControlFlow::Continue
    });
}

/// Backs up when it is time and the drive is there. It is quiet about it, unless it went wrong.
pub fn back_up_if_due() {
    use iterum_components::{Backup, HowOften};
    use iterum_system::backup as store;
    let set: Backup = shell().live.get();
    let every = match set.every {
        HowOften::Never => return,
        HowOften::Daily => 1,
        HowOften::Weekly => 7,
    };
    if set.to.is_empty()
        || !store::has_key()
        || !store::reachable(&set.to)
        || !store::is_due(store::last().as_ref(), every, &set.to, store::now())
    {
        return;
    }
    glib::spawn_future_local(async move {
        let mut c = iterum_ui::alone::command("nice");
        c.args(["-n", "19", "iterumctl", "backup", "now"]).stdin(std::process::Stdio::null());
        let Ok(Ok(o)) = gio::spawn_blocking(move || c.output()).await else { return };
        if !o.status.success() {
            let why = String::from_utf8_lossy(&o.stderr).trim().to_string();
            let show = [("open", tr("Show"))];
            shell().notes.say("dialog-warning", &tr("The backup didn't work"), &tr(&why), &show, |_| {
                let mut c = iterum_ui::alone::command("iterum-settings");
                c.arg("backup");
                crate::apps::spawn(c);
            });
        }
    });
}

/// Says once that NVIDIA's own driver exists. Without it games are slow, and nobody would know why.
fn better_driver() {
    let told = crate::apps::state_dir().join("iterum/told-about-driver");
    glib::spawn_future_local(async move {
        let look = move || {
            // On the USB stick nothing stays installed.
            let stick = std::path::Path::new("/run/archiso").exists();
            let there = std::path::Path::new("/usr/lib/modprobe.d/nvidia-utils.conf").exists();
            if stick || there || told.exists() || !iter::drivers::wanted(&iter::drivers::all(&iter::system::Root::to_read())) {
                return false;
            }
            let _ = told.parent().map(std::fs::create_dir_all);
            std::fs::write(&told, "").is_ok()
        };
        if gio::spawn_blocking(look).await.unwrap_or(false) {
            let show = [("open", tr("Show"))];
            shell().notes.say("video-display", &tr("There is a faster driver for your graphics card"), &tr("Games need it"), &show, |_| {
                let mut c = iterum_ui::alone::command("iterum-settings");
                c.arg("drivers");
                crate::apps::spawn(c);
            });
        }
    });
}

/// Opens a folder in the file manager.
fn open(f: &gio::File) {
    if let Err(e) = gio::AppInfo::launch_default_for_uri(&f.uri(), gio::AppLaunchContext::NONE) {
        eprintln!("{} can't be opened: {e}", f.uri());
    }
}

impl Watch {
    fn plugged_in(self: &Rc<Self>, v: &gio::Volume, before: bool) {
        let how = shell().live.get::<Drives>().when_plugged_in;
        // A drive built into the PC doesn't want this, and it would ask for the administrator's password.
        if how == PluggedIn::Nothing || !v.should_automount() || !v.can_mount() || v.get_mount().is_some() {
            return;
        }
        // An encrypted one asks for its password. Not at the login, where nobody expects the question:
        // without somebody to ask it stays closed.
        let ask = (!before).then(|| gtk::MountOperation::new(gtk::Window::NONE));
        let v2 = v.clone();
        v.mount(gio::MountMountFlags::NONE, ask.as_ref(), gio::Cancellable::NONE, move |r| {
            let name = v2.name().to_string();
            match (r, v2.get_mount()) {
                (Ok(()), Some(m)) if !before => {
                    connected(&name, &m, how);
                    // It may be the drive with the backup.
                    glib::timeout_add_local_once(Duration::from_secs(20), back_up_if_due);
                }
                (Err(e), _) if !e.matches(gio::IOErrorEnum::FailedHandled) && !e.matches(gio::IOErrorEnum::AlreadyMounted) && !before => {
                    shell().notes.say("drive-removable-media", &format!("{} {name}", tr("Can't be opened:")), e.message(), &[], |_| {});
                }
                _ => {}
            }
        });
    }

    fn look_for_space(self: &Rc<Self>) {
        if !shell().live.get::<Drives>().warn_when_full {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let Ok(Ok(all)) = gio::spawn_blocking(iterum_system::drives::read).await else { return };
            for d in all.iter().filter(|d| !d.folder.is_empty()) {
                let Some(free) = d.free else { continue };
                if !iterum_system::drives::is_low(d.size, free) {
                    me.full.borrow_mut().remove(&d.folder);
                } else if me.full.borrow_mut().insert(d.folder.clone()) {
                    let text = format!("{} {}", size(free), tr("are left. Settings shows what takes the space."));
                    shell().notes.say(
                        "drive-harddisk",
                        &format!("{} {}", d.name, tr("is nearly full")),
                        &text,
                        &[("open", tr("Show"))],
                        |_| {
                            let mut c = iterum_ui::alone::command("iterum-settings");
                            c.arg("storage");
                            crate::apps::spawn(c);
                        },
                    );
                }
            }
        });
    }
}

fn connected(name: &str, m: &gio::Mount, how: PluggedIn) {
    match how {
        PluggedIn::Open => open(&m.default_location()),
        PluggedIn::Tell => {
            let m = m.clone();
            let buttons = [("open", tr("Open")), ("away", tr("Remove safely"))];
            let name2 = name.to_string();
            shell().notes.say("drive-removable-media", name, &tr("Plugged in and ready"), &buttons, move |b| {
                if b == "away" {
                    let_go(&name2, &m);
                } else {
                    open(&m.default_location());
                }
            });
        }
        PluggedIn::Connect | PluggedIn::Nothing => {}
    }
}

/// Writes everything to the drive, and says when it can be pulled out.
fn let_go(name: &str, m: &gio::Mount) {
    let name = name.to_string();
    let done = move |r: Result<(), glib::Error>| {
        let text = match &r {
            Ok(()) => tr("You can pull it out now"),
            Err(e) => e.message().to_string(),
        };
        shell().notes.say("media-eject", &name, &text, &[], |_| {});
    };
    if m.can_eject() {
        m.eject_with_operation(gio::MountUnmountFlags::NONE, gio::MountOperation::NONE, gio::Cancellable::NONE, done);
    } else {
        m.unmount_with_operation(gio::MountUnmountFlags::NONE, gio::MountOperation::NONE, gio::Cancellable::NONE, done);
    }
}
