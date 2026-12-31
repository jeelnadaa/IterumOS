// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel that shows what is inside the chosen file, and the window with its properties.

use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_ui::tr;

use crate::item;

fn line(name: &str, value: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let l = gtk::Label::builder().label(name).xalign(0.0).yalign(0.0).width_chars(11).build();
    l.add_css_class("muted");
    b.append(&l);
    b.append(
        &gtk::Label::builder()
            .label(value)
            .xalign(0.0)
            .hexpand(true)
            .selectable(true)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .build(),
    );
    b
}

fn facts(i: &gio::FileInfo) -> Vec<(String, String)> {
    let f = item::file(i);
    let mut all = vec![(tr("Type"), item::kind(i))];
    if !item::is_folder(i) {
        all.push((tr("Size"), item::size_of(i)));
    }
    all.push((tr("Changed"), item::date(i)));
    if let Some(t) = Some(i.attribute_uint64("time::created"))
        .filter(|t| *t > 0)
        .and_then(|t| glib::DateTime::from_unix_utc(t as i64).ok())
        .and_then(|t| t.to_local().ok())
    {
        all.push((tr("Made"), item::when(&t)));
    }
    if let Some(p) = f.parent() {
        all.push((tr("In"), p.path().map_or_else(|| p.uri().to_string(), |p| p.to_string_lossy().into_owned())));
    }
    if let Some(o) = i.attribute_byte_string("trash::orig-path") {
        all.push((tr("Was in"), o.to_string()));
    }
    if let Some(l) = i.symlink_target() {
        all.push((tr("Link to"), l.to_string_lossy().into_owned()));
    }
    all
}

/// The start of a text file, or nothing if it isn't text.
fn text(path: &std::path::Path) -> Option<String> {
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(8000).read_to_end(&mut data).ok()?;
    if data.contains(&0) {
        return None;
    }
    let t = String::from_utf8_lossy(&data);
    Some(t.lines().take(80).map(|l| l.chars().take(200).collect::<String>()).collect::<Vec<_>>().join("\n"))
}

pub fn fill(panel: &gtk::Box, i: Option<&gio::FileInfo>) {
    while let Some(c) = panel.first_child() {
        panel.remove(&c);
    }
    let Some(i) = i else {
        let l = gtk::Label::builder()
            .label(tr("Choose a file to see it here"))
            .wrap(true)
            .vexpand(true)
            .justify(gtk::Justification::Center)
            .build();
        l.add_css_class("muted");
        panel.append(&l);
        return;
    };
    let kind = i.content_type().unwrap_or_default();
    let path = item::file(i).path();
    let shot = gtk::Box::builder().height_request(140).build();
    shot.add_css_class("well");
    shot.add_css_class("shot");
    if gio::content_type_is_a(&kind, "text/plain")
        && let Some(t) = path.as_deref().and_then(text)
    {
        let l = gtk::Label::builder().label(&t).xalign(0.0).yalign(0.0).build();
        l.add_css_class("paper-text");
        let s = gtk::ScrolledWindow::builder().child(&l).hexpand(true).build();
        s.update_property(&[Property::Label(&tr("Start of the file"))]);
        shot.append(&s);
    } else {
        let image = gtk::Image::builder().hexpand(true).build();
        item::show_icon(&image, i, 152);
        shot.append(&image);
    }
    panel.append(&shot);
    let n = gtk::Label::builder().label(i.display_name()).xalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).build();
    n.add_css_class("name");
    panel.append(&n);
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(5).build();
    let below = gtk::Label::new(None);
    item::show_below(&below, i);
    for (row, (name, value)) in [
        (if item::is_folder(i) { tr("Holds") } else { tr("Size") }, below),
        (tr("Changed"), gtk::Label::new(Some(&item::date(i)))),
        (tr("Kind"), gtk::Label::new(Some(&item::kind(i)))),
    ]
    .into_iter()
    .enumerate()
    {
        let l = gtk::Label::builder().label(&name).xalign(0.0).yalign(0.0).build();
        l.add_css_class("muted");
        value.set_xalign(0.0);
        value.set_wrap(true);
        value.set_hexpand(true);
        grid.attach(&l, 0, row as i32, 1, 1);
        grid.attach(&value, 1, row as i32, 1, 1);
    }
    grid.add_css_class("facts");
    panel.append(&grid);
    let open = gtk::Button::builder().label(tr("Open")).action_name("win.open").build();
    open.add_css_class("suggested-action");
    panel.append(&open);
    let two = gtk::Box::builder().spacing(8).homogeneous(true).build();
    let with = |icon: &str, word: String| {
        let l = gtk::Box::builder().spacing(7).halign(gtk::Align::Center).build();
        l.append(&gtk::Image::builder().icon_name(icon).pixel_size(15).build());
        l.append(&gtk::Label::new(Some(&word)));
        (l, word)
    };
    let (child, word) = with("emblem-shared-symbolic", tr("Share"));
    let menu = gio::Menu::new();
    for (name, action) in
        [("Send by e-mail", "win.mail"), ("Copy", "win.copy"), ("Copy where it is", "win.copy-path"), ("Compress", "win.compress")]
    {
        menu.append(Some(&tr(name)), Some(action));
    }
    let share = gtk::MenuButton::builder().child(&child).menu_model(&menu).build();
    share.update_property(&[Property::Label(&word)]);
    two.append(&share);
    let (child, word) = with("user-trash-symbolic", tr("Trash"));
    let trash = gtk::Button::builder().child(&child).action_name("win.trash").tooltip_text(tr("Move to the trash")).build();
    trash.update_property(&[Property::Label(&word)]);
    two.append(&trash);
    panel.append(&two);
}

/// Counts what is in a folder, without following links.
fn weigh(f: &gio::File, stop: &gio::Cancellable) -> (u64, u64) {
    let Ok(all) =
        f.enumerate_children("standard::name,standard::type,standard::size", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, Some(stop))
    else {
        return (0, 0);
    };
    all.filter_map(Result::ok).fold((0, 0), |(n, s), i| {
        let (a, b) = if item::is_folder(&i) { weigh(&f.child(i.name()), stop) } else { (0, i.size().max(0) as u64) };
        (n + 1 + a, s + b)
    })
}

pub fn properties(parent: &gtk::ApplicationWindow, all: &[gio::FileInfo]) {
    let Some(first) = all.first() else { return };
    let title = if all.len() == 1 { first.display_name().to_string() } else { format!("{} {}", all.len(), tr("things")) };
    let w = gtk::Window::builder().transient_for(parent).title(&title).default_width(420).modal(false).resizable(false).build();
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(20)
        .margin_bottom(20)
        .margin_start(22)
        .margin_end(22)
        .build();
    let image = gtk::Image::new();
    item::show_icon(&image, first, 72);
    page.append(&image);
    let n = gtk::Label::builder().label(&title).wrap(true).wrap_mode(pango::WrapMode::WordChar).justify(gtk::Justification::Center).build();
    n.add_css_class("heading");
    page.append(&n);
    if all.len() == 1 {
        for (a, b) in facts(first) {
            page.append(&line(&a, &b));
        }
    }
    let stop = gio::Cancellable::new();
    if all.len() > 1 || item::is_folder(first) {
        let l = line(&tr("Content"), &tr("Counting…"));
        page.append(&l);
        let files: Vec<(gio::File, bool, u64)> = all.iter().map(|i| (item::file(i), item::is_folder(i), i.size().max(0) as u64)).collect();
        let (s, label) = (stop.clone(), l.last_child().and_downcast::<gtk::Label>());
        glib::spawn_future_local(async move {
            let sum = gio::spawn_blocking(move || {
                files.iter().fold((0, 0), |(n, b), (f, folder, size)| {
                    let (x, y) = if *folder { weigh(f, &s) } else { (1, *size) };
                    (n + x, b + y)
                })
            });
            if let (Ok((n, bytes)), Some(l)) = (sum.await, label) {
                l.set_label(&format!("{n} {}, {}", tr("things"), item::size(bytes)));
            }
        });
    }
    if let ([i], Some(path)) = (all, item::file(first).path())
        && !i.is_symlink()
    {
        page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        page.append(&rights(i, path));
    }
    w.set_child(Some(&page));
    w.connect_close_request(move |_| {
        // Counting a whole disk goes on for long, and nobody needs it any more.
        stop.cancel();
        glib::Propagation::Proceed
    });
    let keys = gtk::EventControllerKey::new();
    let weak = w.downgrade();
    keys.connect_key_pressed(move |_, k, _, _| {
        if k == gtk::gdk::Key::Escape
            && let Some(w) = weak.upgrade()
        {
            w.close();
        }
        glib::Propagation::Proceed
    });
    w.add_controller(keys);
    w.present();
}

/// Who may do what with it.
fn rights(i: &gio::FileInfo, path: std::path::PathBuf) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let mode = i.attribute_uint32("unix::mode");
    // SAFETY-free: the owner of our own process entry is us.
    let mine = std::fs::metadata("/proc/self").is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == i.attribute_uint32("unix::uid"));
    let error = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    error.add_css_class("bad");
    let path = Rc::new(path);
    let set = {
        let error = error.clone();
        Rc::new(move |clear: u32, put: u32| {
            // Read again, because another switch may have changed it.
            let done = std::fs::metadata(&*path)
                .and_then(|m| std::fs::set_permissions(&*path, std::fs::Permissions::from_mode((m.permissions().mode() & !clear) | put)));
            error.set_visible(done.is_err());
            if let Err(e) = done {
                error.set_label(&e.to_string());
            }
        })
    };
    let folder = item::is_folder(i);
    for (name, shift) in [(tr("You"), 6), (tr("Group"), 3), (tr("Everyone"), 0)] {
        let l = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::builder().label(&name).xalign(0.0).hexpand(true).build();
        l.append(&label);
        let list = gtk::DropDown::from_strings(&[&tr("Nothing"), &tr("Look only"), &tr("Look and change")]);
        list.set_selected(match (mode >> shift) & 6 {
            0 | 2 => 0,
            4 => 1,
            _ => 2,
        });
        list.set_sensitive(mine);
        iterum_ui::controls::name_list(&list, &format!("{name}: {}", tr("may")));
        let set = set.clone();
        list.connect_selected_notify(move |d| {
            let look = [0, 4, 6][d.selected().min(2) as usize];
            // A folder that may be read must also be allowed to be entered.
            let enter = if folder && look > 0 { 1 } else { 0 };
            set((if folder { 7 } else { 6 }) << shift, (look | enter) << shift);
        });
        l.append(&list);
        b.append(&l);
    }
    if !folder {
        let l = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        l.append(&gtk::Label::builder().label(tr("May be started as a program")).xalign(0.0).hexpand(true).build());
        let s = gtk::Switch::builder().active(mode & 0o100 != 0).sensitive(mine).build();
        s.update_property(&[Property::Label(&tr("May be started as a program"))]);
        s.connect_active_notify(move |s| if s.is_active() { set(0, 0o111) } else { set(0o111, 0) });
        l.append(&s);
        b.append(&l);
    }
    b.append(&error);
    b.upcast()
}
