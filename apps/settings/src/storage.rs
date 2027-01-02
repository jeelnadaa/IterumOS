// SPDX-License-Identifier: GPL-3.0-or-later
//! Drives, how full they are, and what takes the space. The same as `iterumctl drives` and `iter clean`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_system::drives::{self, Drive};
use iterum_system::load::size;
use iterum_system::udisks;
use iterum_ui::controls::{fact, named_button};
use iterum_ui::tr;

use crate::look::card;
use crate::pc::{act, says, words};

struct Page {
    all: gtk::Box,
    error: gtk::Label,
    shown: RefCell<Option<Vec<Drive>>>,
    busy: Cell<bool>,
    monitor: gio::VolumeMonitor,
}

pub fn page() -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    error.add_css_class("bad");
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&error);
    column.append(&all);
    column.append(&how_they_are());
    let title = gtk::Label::builder().label(tr("What takes space")).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
    title.add_css_class("heading");
    column.append(&title);
    column.append(&what_takes_space());
    let p = Rc::new(Page { all, error, shown: RefCell::default(), busy: Cell::default(), monitor: gio::VolumeMonitor::get() });
    p.look();
    let weak = Rc::downgrade(&p);
    glib::timeout_add_local(Duration::from_secs(3), move || {
        let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
        if p.all.is_mapped() {
            p.look();
        }
        glib::ControlFlow::Continue
    });
    let keep = RefCell::new(Some(p));
    column.connect_unrealize(move |_| drop(keep.take()));
    column.upcast()
}

impl Page {
    fn look(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(drives::read).await.unwrap_or_else(|_| Err(String::new())).unwrap_or_default();
            me.busy.set(false);
            if me.shown.borrow().as_ref() != Some(&now) {
                while let Some(c) = me.all.first_child() {
                    me.all.remove(&c);
                }
                me.all.append(&card(now.iter().map(|d| me.drive(d))));
                me.shown.replace(Some(now));
            }
        });
    }

    fn done(self: &Rc<Self>, r: Result<(), String>) {
        self.error.set_visible(r.is_err());
        self.error.set_label(&r.err().map_or(String::new(), |e| tr(&e)));
        self.shown.replace(None);
        self.look();
    }

    fn drive(self: &Rc<Self>, d: &Drive) -> gtk::ListBoxRow {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let button = |text: String| {
            let b = named_button(&text, &format!("{text}: {}", d.name));
            ends.append(&b);
            b
        };
        let format = tr(match d.format.as_str() {
            "ntfs" => "Windows (NTFS)",
            "vfat" => "FAT",
            "exfat" => "exFAT",
            "crypto_LUKS" => "Encrypted",
            "BitLocker" => "Encrypted by Windows",
            "apfs" | "hfsplus" => "Mac",
            "" => "No format yet",
            f => f,
        });
        let help = match d.free {
            Some(free) => {
                let bar = gtk::LevelBar::builder()
                    .value(d.size.saturating_sub(free) as f64 / d.size.max(1) as f64)
                    .width_request(110)
                    .valign(gtk::Align::Center)
                    .build();
                // It says how full it is, and full isn't good.
                for o in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
                    bar.remove_offset_value(Some(o));
                }
                bar.update_property(&[Property::Label(&format!("{}: {}", tr("Used"), d.name))]);
                ends.prepend(&bar);
                format!("{} {} {} · {format}", size(free), tr("free of"), size(d.size))
            }
            None => format!("{} · {format} · {}", size(d.size), tr("not connected")),
        };
        if d.format.is_empty() {
            // Nothing can be opened on it.
        } else if d.folder.is_empty() {
            let (me, d) = (self.clone(), d.clone());
            button(tr("Connect")).connect_clicked(move |b| me.connect(&d, b));
        } else {
            let folder = gio::File::for_path(&d.folder);
            button(tr("Open")).connect_clicked(move |b| {
                let window = b.root().and_downcast::<gtk::Window>();
                gtk::FileLauncher::new(Some(&folder)).launch(window.as_ref(), gio::Cancellable::NONE, |_| {});
            });
            if !d.system {
                let (me, d) = (self.clone(), d.clone());
                button(tr("Remove safely")).connect_clicked(move |b| {
                    b.set_sensitive(false);
                    let (me, d) = (me.clone(), d.clone());
                    glib::spawn_future_local(async move {
                        let r = gio::spawn_blocking(move || drives::disconnect(&d)).await;
                        me.done(r.unwrap_or(Ok(())));
                    });
                });
            }
        }
        if !d.system {
            let (me, d) = (self.clone(), d.clone());
            button(tr("Format")).connect_clicked(move |b| me.ask_for_format(&d, b));
        }
        fact(&d.name, &help, &ends)
    }

    /// Everything on it will be gone, so this asks for more than one click.
    fn ask_for_format(self: &Rc<Self>, d: &Drive, from: &gtk::Button) {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
        for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
            m(column.upcast_ref(), 16);
        }
        let what = if d.removable {
            tr("Everything on it will be gone for good, on all its parts.")
        } else {
            tr("Everything in this part of the disk will be gone for good. The other parts stay.")
        };
        let warn = gtk::Label::builder().label(format!("{} ({})\n{what}", d.name, size(d.size))).wrap(true).xalign(0.0).build();
        column.append(&warn);
        let kinds = udisks::FORMATS.map(|f| tr(f.1));
        let kind = gtk::DropDown::from_strings(&kinds.each_ref().map(String::as_str));
        iterum_ui::controls::name_list(&kind, &tr("For which PCs"));
        let name = gtk::Entry::builder().max_length(15).build();
        name.update_property(&[Property::Label(&tr("Its new name"))]);
        let secret = gtk::Switch::builder().valign(gtk::Align::Center).sensitive(false).build();
        secret.update_property(&[Property::Label(&tr("Encrypt it"))]);
        let password = gtk::PasswordEntry::builder().show_peek_icon(true).build();
        password.update_property(&[Property::Label(&tr("Password"))]);
        let again = gtk::PasswordEntry::new();
        again.update_property(&[Property::Label(&tr("Password once more"))]);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        words.append(&card([
            fact(&tr("Password"), &tr("Without it nobody can open the drive, not even you"), &password),
            fact(&tr("Password once more"), "", &again),
        ]));
        words.set_visible(false);
        column.append(&card([
            fact(&tr("For which PCs"), "", &kind),
            fact(&tr("Its new name"), "", &name),
            fact(&tr("Encrypt it"), &tr("Only for PCs with Linux"), &secret),
        ]));
        column.append(&words);
        let why = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
        why.add_css_class("bad");
        column.append(&why);
        let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        let cancel = gtk::Button::with_label(&tr("Cancel"));
        let go = gtk::Button::with_label(&tr("Delete everything and format"));
        go.add_css_class("destructive-action");
        ends.append(&cancel);
        ends.append(&go);
        column.append(&ends);
        let w = gtk::Window::builder().title(tr("Format a drive")).modal(true).default_width(520).resizable(false).child(&column).build();
        w.set_transient_for(from.root().and_downcast::<gtk::Window>().as_ref());
        kind.connect_selected_notify({
            let secret = secret.clone();
            move |k| {
                let can = udisks::FORMATS[k.selected() as usize].0 == "ext4";
                secret.set_sensitive(can);
                secret.set_active(secret.is_active() && can);
            }
        });
        secret.connect_active_notify(move |s| words.set_visible(s.is_active()));
        cancel.connect_clicked({
            let w = w.downgrade();
            move |_| w.upgrade().into_iter().for_each(|w| w.close())
        });
        let (me, d, win) = (self.clone(), d.clone(), w.downgrade());
        go.connect_clicked(move |b| {
            let say = |t: String| {
                why.set_label(&t);
                why.set_visible(!t.is_empty());
            };
            let secret = secret.is_active().then(|| password.text().to_string());
            if secret.as_deref() == Some("") {
                return say(tr("A password is needed."));
            }
            if secret.is_some() && password.text() != again.text() {
                return say(tr("The passwords aren't the same."));
            }
            say(String::new());
            b.set_sensitive(false);
            b.set_label(&tr("Formatting…"));
            let (d, kind, name) = (d.clone(), udisks::FORMATS[kind.selected() as usize].0, name.text().to_string());
            let (me, win, why, b) = (me.clone(), win.clone(), why.clone(), b.clone());
            glib::spawn_future_local(async move {
                let r = gio::spawn_blocking(move || udisks::format(&d, kind, &name, secret.as_deref()))
                    .await
                    .unwrap_or_else(|_| Err(String::new()));
                match r {
                    Ok(()) => {
                        if let Some(w) = win.upgrade() {
                            w.close();
                        }
                        me.done(Ok(()));
                    }
                    Err(e) => {
                        why.set_label(&tr(&e));
                        why.set_visible(true);
                        b.set_label(&tr("Delete everything and format"));
                        b.set_sensitive(true);
                    }
                }
            });
        });
        w.present();
        cancel.grab_focus();
    }

    fn connect(self: &Rc<Self>, d: &Drive, b: &gtk::Button) {
        b.set_sensitive(false);
        let me = self.clone();
        let mine = |v: &gio::Volume| v.identifier("unix-device").is_some_and(|x| x == d.device);
        // This way it can ask for the password of an encrypted drive.
        if let Some(v) = self.monitor.volumes().into_iter().find(mine) {
            let ask = gtk::MountOperation::new(b.root().and_downcast::<gtk::Window>().as_ref());
            v.mount(gio::MountMountFlags::NONE, Some(&ask), gio::Cancellable::NONE, move |r| {
                me.done(r.or_else(|e| if e.matches(gio::IOErrorEnum::FailedHandled) { Ok(()) } else { Err(e.message().to_string()) }));
            });
            return;
        }
        let d = d.clone();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || drives::connect(&d)).await;
            me.done(r.unwrap_or_else(|_| Err(String::new())).map(drop));
        });
    }
}

/// What the disks say about themselves. Those that say nothing, such as most sticks, are left out.
fn how_they_are() -> gtk::Box {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let to = all.clone();
    glib::spawn_future_local(async move {
        let Ok(Ok(disks)) = gio::spawn_blocking(udisks::health).await else { return };
        let rows: Vec<_> = disks
            .iter()
            .filter_map(|h| {
                let fine = h.fine?;
                let mut more = vec![];
                more.extend(h.temperature.map(|t| format!("{t} °C")));
                more.extend(h.used.map(|u| format!("{} {u} %", tr("used up:"))));
                more.extend(h.hours.map(|n| format!("{n} {}", tr("hours on"))));
                let help =
                    if h.warnings.is_empty() { more.join(" · ") } else { h.warnings.iter().map(|w| tr(w)).collect::<Vec<_>>().join(" ") };
                let word = says(&if fine { tr("Fine") } else { tr("Not fine") });
                if !fine {
                    word.add_css_class("bad");
                }
                Some(fact(&format!("{}: {}", tr("Health"), h.name), &help, &word))
            })
            .collect();
        if !rows.is_empty() {
            to.append(&card(rows));
        }
    });
    all
}

/// Each kind is measured by itself, so that a large folder doesn't keep the others waiting.
fn what_takes_space() -> gtk::ListBox {
    card(drives::kinds(&glib::home_dir()).into_iter().map(|(id, name, folders)| {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let taken = says("…");
        ends.append(&taken);
        let measure = {
            let taken = taken.clone();
            move || {
                let (taken, folders) = (taken.clone(), folders.clone());
                glib::spawn_future_local(async move {
                    let n = gio::spawn_blocking(move || folders.iter().map(|f| drives::taken(f)).sum::<u64>()).await;
                    taken.set_label(&size(n.unwrap_or(0)));
                });
            }
        };
        measure();
        let help = match id {
            "trash" => "Files you have thrown away",
            "installed-packages" => "Only needed to install the same version again",
            "previews" => "They are made again when they are needed",
            _ => "",
        };
        let line: Option<Vec<String>> = match id {
            "trash" => Some(words(&["gio", "trash", "--empty"])),
            "installed-packages" => Some(words(&["pkexec", "/usr/bin/iter", "clean"])),
            "previews" => Some(words(&["iterumctl", "drives", "clean", "previews"])),
            _ => None,
        };
        if let Some(line) = line {
            let b = named_button(&tr("Clean up"), &format!("{}: {}", tr("Clean up"), tr(name)));
            b.connect_clicked(move |b| {
                let (b, line, measure) = (b.clone(), line.clone(), measure.clone());
                glib::spawn_future_local(async move {
                    // What is in the trash can't be brought back after this.
                    if id == "trash" {
                        let q = gtk::AlertDialog::builder()
                            .message(tr("Empty the trash?"))
                            .detail(tr("The files in it are gone for good."))
                            .buttons([tr("Cancel"), tr("Empty")])
                            .cancel_button(0)
                            .default_button(0)
                            .modal(true)
                            .build();
                        let window = b.root().and_downcast::<gtk::Window>();
                        if q.choose_future(window.as_ref()).await != Ok(1) {
                            return;
                        }
                    }
                    act(&b, line, move |_| measure());
                });
            });
            ends.append(&b);
        }
        fact(&tr(name), &tr(help), &ends)
    }))
}
