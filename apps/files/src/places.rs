// SPDX-License-Identifier: GPL-3.0-or-later
//! The places on the left: folders of the user, drives, and the trash.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_ui::tr;

type Go = Rc<dyn Fn(&gio::File)>;
type Drop = Rc<dyn Fn(Vec<gio::File>, gio::File, bool)>;

pub struct Places {
    pub widget: gtk::ScrolledWindow,
    list: gtk::ListBox,
    monitor: gio::VolumeMonitor,
    rows: RefCell<Vec<Row>>,
    go: Go,
    drop: Drop,
    fail: Rc<dyn Fn(&str)>,
    narrow: Cell<bool>,
}

#[derive(Clone)]
enum Target {
    Folder(gio::File),
    /// A drive that has to be opened first.
    Volume(gio::Volume),
}

#[derive(Clone)]
struct Row {
    group: &'static str,
    name: String,
    icon: gio::Icon,
    target: Target,
    /// Can be ejected or let go.
    mount: Option<gio::Mount>,
}

fn themed(n: &str) -> gio::Icon {
    gio::ThemedIcon::new(n).upcast()
}

/// Folders the user marked, in the file all GTK programs share.
fn bookmarks() -> Vec<(gio::File, String)> {
    let text = std::fs::read_to_string(glib::user_config_dir().join("gtk-3.0/bookmarks")).unwrap_or_default();
    text.lines()
        .filter(|l| l.contains("://"))
        .map(|l| {
            let (uri, name) = l.split_once(' ').unwrap_or((l, ""));
            let f = gio::File::for_uri(uri);
            let name = if name.is_empty() { crate::ops::name_of(&f) } else { name.into() };
            (f, name)
        })
        .collect()
}

/// Adds a folder to the marked ones, or takes it away.
pub fn toggle_bookmark(f: &gio::File) -> std::io::Result<()> {
    let path = glib::user_config_dir().join("gtk-3.0/bookmarks");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let uri = f.uri();
    let is = |l: &&str| l.split(' ').next() == Some(uri.as_str());
    let new: String = if text.lines().any(|l| is(&l)) {
        text.lines().filter(|l| !is(l)).map(|l| format!("{l}\n")).collect()
    } else {
        format!("{text}{uri}\n")
    };
    std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
    std::fs::write(path, new)
}

pub fn is_bookmark(f: &gio::File) -> bool {
    bookmarks().iter().any(|(b, _)| b.equal(f))
}

impl Places {
    pub fn new(go: Go, drop: Drop, fail: Rc<dyn Fn(&str)>) -> Rc<Self> {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).activate_on_single_click(true).build();
        list.add_css_class("sidebar");
        list.update_property(&[Property::Label(&tr("Places"))]);
        let widget = gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let me = Rc::new(Self {
            widget,
            list,
            monitor: gio::VolumeMonitor::get(),
            rows: RefCell::default(),
            go,
            drop,
            fail,
            narrow: Cell::new(false),
        });
        let weak = Rc::downgrade(&me);
        me.list.connect_row_activated(move |_, r| {
            if let Some(m) = weak.upgrade() {
                m.open(r.index() as usize);
            }
        });
        let weak = Rc::downgrade(&me);
        me.list.set_header_func(move |row, before| {
            let Some(m) = weak.upgrade() else { return };
            let rows = m.rows.borrow();
            let group = |r: &gtk::ListBoxRow| rows.get(r.index() as usize).map(|r| r.group);
            if before.is_none_or(|b| group(b) != group(row)) && group(row).is_some_and(|g| !g.is_empty()) {
                let l = gtk::Label::builder()
                    .label(tr(group(row).unwrap_or("")))
                    .xalign(0.0)
                    .margin_top(14)
                    .margin_bottom(5)
                    .margin_start(10)
                    .build();
                for c in ["muted", "small", "heading"] {
                    l.add_css_class(c);
                }
                row.set_header(Some(&l));
            } else {
                row.set_header(gtk::Widget::NONE);
            }
        });
        // Plugging in a drive shows it at once.
        for signal in ["volume-added", "volume-removed", "volume-changed", "mount-added", "mount-removed", "mount-changed"] {
            let weak = Rc::downgrade(&me);
            me.monitor.connect_local(signal, false, move |_| {
                if let Some(m) = weak.upgrade() {
                    m.fill();
                }
                None
            });
        }
        me.fill();
        me
    }

    /// Shows only the pictures, when the window is narrow.
    pub fn only_signs(&self, on: bool) {
        self.narrow.set(on);
        iterum_ui::fold::only_signs(&self.list, on);
    }

    pub fn fill(self: &Rc<Self>) {
        let mut rows = Vec::new();
        let home = gio::File::for_path(glib::home_dir());
        let mut add = |group, name: String, icon: gio::Icon, target, mount| rows.push(Row { group, name, icon, target, mount });
        add("", tr("Home"), themed("user-home-symbolic"), Target::Folder(home.clone()), None);
        use glib::UserDirectory as U;
        for (d, icon) in [
            (U::Desktop, "computer-symbolic"),
            (U::Documents, "folder-documents-symbolic"),
            (U::Downloads, "folder-download-symbolic"),
            (U::Pictures, "folder-pictures-symbolic"),
            (U::Music, "folder-music-symbolic"),
            (U::Videos, "folder-videos-symbolic"),
        ] {
            // Where a folder is missing, the system names the home folder instead.
            if let Some(p) = glib::user_special_dir(d).filter(|p| p.is_dir() && *p != glib::home_dir()) {
                let f = gio::File::for_path(&p);
                add("", crate::ops::name_of(&f), themed(icon), Target::Folder(f), None);
            }
        }
        for (f, name) in bookmarks() {
            add("Marked", name, themed("folder-symbolic"), Target::Folder(f), None);
        }
        add("Drives", tr("This PC"), themed("drive-harddisk-symbolic"), Target::Folder(gio::File::for_path("/")), None);
        let mut shown: Vec<gio::File> = Vec::new();
        for v in self.monitor.volumes() {
            let mount = v.get_mount();
            let target = match &mount {
                Some(m) => {
                    shown.push(m.root());
                    Target::Folder(m.root())
                }
                None => Target::Volume(v.clone()),
            };
            add("Drives", v.name().into(), v.symbolic_icon(), target, mount);
        }
        for m in self.monitor.mounts() {
            // Folders that programs use among themselves look like drives, but aren't.
            let inner = m.root().path().is_some_and(|p| p.starts_with(glib::user_runtime_dir()));
            if m.volume().is_none() && !m.is_shadowed() && !inner && !shown.iter().any(|s| s.equal(&m.root())) {
                add("Drives", m.name().into(), m.symbolic_icon(), Target::Folder(m.root()), Some(m.clone()));
            }
        }
        add("Drives", tr("Network"), themed("network-workgroup-symbolic"), Target::Folder(gio::File::for_uri("network:///")), None);
        add("Drives", tr("Trash"), themed("user-trash-symbolic"), Target::Folder(gio::File::for_uri("trash:///")), None);
        *self.rows.borrow_mut() = rows.clone();
        self.list.remove_all();
        for r in &rows {
            self.list.append(&self.row(r));
        }
        iterum_ui::fold::only_signs(&self.list, self.narrow.get());
    }

    fn row(self: &Rc<Self>, r: &Row) -> gtk::ListBoxRow {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 11);
        line.append(&gtk::Image::builder().gicon(&r.icon).pixel_size(18).build());
        line.append(&gtk::Label::builder().label(&r.name).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
        if let Some(m) = r.mount.clone().filter(|m| m.can_unmount() || m.can_eject()) {
            let b = iterum_ui::controls::icon_button("media-eject-symbolic", &format!("{} {}", tr("Remove safely:"), r.name));
            b.add_css_class("flat");
            let fail = self.fail.clone();
            b.connect_clicked(move |_| {
                let fail = fail.clone();
                let done = move |r: Result<(), glib::Error>| {
                    if let Err(e) = r {
                        fail(e.message());
                    }
                };
                let ask = gio::MountOperation::NONE;
                if m.can_eject() {
                    m.eject_with_operation(gio::MountUnmountFlags::NONE, ask, gio::Cancellable::NONE, done);
                } else {
                    m.unmount_with_operation(gio::MountUnmountFlags::NONE, ask, gio::Cancellable::NONE, done);
                }
            });
            line.append(&b);
        }
        let row = gtk::ListBoxRow::builder().child(&line).build();
        row.update_property(&[Property::Label(&r.name)]);
        if let Target::Folder(to) = &r.target {
            let t = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
            let (drop, to) = (self.drop.clone(), to.clone());
            t.connect_drop(move |t, v, _, _| {
                let Ok(files) = v.get::<gdk::FileList>() else { return false };
                drop(files.files(), to.clone(), t.current_event_state().contains(gdk::ModifierType::CONTROL_MASK));
                true
            });
            row.add_controller(t);
        }
        row
    }

    fn open(self: &Rc<Self>, n: usize) {
        let Some(r) = self.rows.borrow().get(n).cloned() else { return };
        match r.target {
            Target::Folder(f) => (self.go)(&f),
            Target::Volume(v) => {
                let (go, fail, volume) = (self.go.clone(), self.fail.clone(), v.clone());
                let window = self.widget.root().and_downcast::<gtk::Window>();
                // Asks for the password of an encrypted drive.
                let ask = gtk::MountOperation::new(window.as_ref());
                v.mount(gio::MountMountFlags::NONE, Some(&ask), gio::Cancellable::NONE, move |r| match (r, volume.get_mount()) {
                    (Ok(()), Some(m)) => go(&m.root()),
                    (Err(e), _) if !e.matches(gio::IOErrorEnum::FailedHandled) => fail(e.message()),
                    _ => {}
                });
            }
        }
    }

    /// Marks the place the window shows.
    pub fn mark(&self, at: &gio::File) {
        let n = self.rows.borrow().iter().position(|r| matches!(&r.target, Target::Folder(f) if f.equal(at)));
        self.list.select_row(n.and_then(|n| self.list.row_at_index(n as i32)).as_ref());
    }
}
