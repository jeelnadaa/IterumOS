// SPDX-License-Identifier: GPL-3.0-or-later
//! What a file is called, how big it is and what it looks like.

use std::cell::RefCell;
use std::collections::HashMap;

use gtk::gdk_pixbuf::Pixbuf;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_ui::tr;

pub const LOOK: &str = "standard::*,time::modified,time::modified-usec,time::created,access::can-write,access::can-execute,unix::mode,unix::uid,owner::user,trash::orig-path,trash::deletion-date,thumbnail::path,mountable::*";

pub fn info(o: &glib::Object) -> Option<gio::FileInfo> {
    o.downcast_ref::<gio::FileInfo>().cloned()
}

/// Our lists put the file itself into its description.
pub fn file(i: &gio::FileInfo) -> gio::File {
    i.attribute_object("standard::file").and_downcast().unwrap_or_else(|| gio::File::for_path("/"))
}

pub fn is_folder(i: &gio::FileInfo) -> bool {
    i.file_type() == gio::FileType::Directory
}

/// The name to show, without its ending if the user doesn't want to see endings.
pub fn name(i: &gio::FileInfo, endings: bool) -> String {
    let n = i.display_name().to_string();
    if endings || is_folder(i) {
        return n;
    }
    match n.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.into(),
        _ => n,
    }
}

pub fn kind(i: &gio::FileInfo) -> String {
    if is_folder(i) {
        return tr("Folder");
    }
    i.content_type().map(|t| gio::content_type_get_description(&t).to_string()).unwrap_or_default()
}

/// A size the way people read it, like Task Manager shows it.
pub fn size(bytes: u64) -> String {
    glib::format_size(bytes).replace('\u{a0}', " ")
}

pub fn size_of(i: &gio::FileInfo) -> String {
    if is_folder(i) { String::new() } else { size(i.size().max(0) as u64) }
}

pub fn date(i: &gio::FileInfo) -> String {
    i.modification_date_time().and_then(|t| t.to_local().ok()).map(|t| when(&t)).unwrap_or_default()
}

/// Close dates in words, others as numbers.
pub fn when(t: &glib::DateTime) -> String {
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    let days = (now.year() - t.year()) * 366 + now.day_of_year() - t.day_of_year();
    let clock = t.format("%H:%M").map(String::from).unwrap_or_default();
    match days {
        0 => format!("{} {clock}", tr("Today")),
        1 => format!("{} {clock}", tr("Yesterday")),
        _ => t.format("%d/%m/%Y %H:%M").map(String::from).unwrap_or_default(),
    }
}

/// An open lock on nothing: remembers small pictures so scrolling stays smooth.
struct Pictures {
    all: HashMap<String, gdk::Texture>,
    order: Vec<String>,
}

thread_local! {
    static KNOWN: RefCell<Pictures> = RefCell::new(Pictures { all: HashMap::new(), order: Vec::new() });
}
const REMEMBER: usize = 400;

/// Pictures larger than this are shown as an icon, because opening them takes too long.
const LARGEST: i64 = 80_000_000;

/// Shows the icon at once, and the picture itself when it is ready.
pub fn show_icon(image: &gtk::Image, i: &gio::FileInfo, pixels: i32) {
    image.set_pixel_size(pixels);
    match i.icon() {
        Some(icon) => image.set_from_gicon(&icon),
        None => image.set_icon_name(Some("text-x-generic")),
    }
    if pixels < 32 {
        return;
    }
    let f = file(i);
    let picture = i.content_type().is_some_and(|t| gio::content_type_is_a(&t, "image/*")) && i.size() < LARGEST;
    let path =
        i.attribute_as_string("thumbnail::path").map(|p| std::path::PathBuf::from(p.as_str())).or_else(|| f.path().filter(|_| picture));
    let Some(path) = path else { return };
    let changed = i.modification_date_time().map_or(0, |t| t.to_unix());
    let key = format!("{pixels} {changed} {}", f.uri());
    if let Some(t) = KNOWN.with(|k| k.borrow().all.get(&key).cloned()) {
        image.set_paintable(Some(&t));
        return;
    }
    // A row can be used for another file by the time the picture is ready.
    image.set_widget_name(&key);
    let (weak, scale) = (image.downgrade(), image.scale_factor().max(1));
    glib::spawn_future_local(async move {
        let p = pixels * scale;
        let made = gio::spawn_blocking(move || {
            let b = Pixbuf::from_file_at_scale(path, p, p, true).ok()?;
            // Phones store pictures lying on their side.
            let b = b.apply_embedded_orientation().unwrap_or(b);
            Some((b.width(), b.height(), b.has_alpha(), b.rowstride() as usize, b.read_pixel_bytes()))
        });
        let Ok(Some((w, h, alpha, stride, bytes))) = made.await else { return };
        let format = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
        let t: gdk::Texture = gdk::MemoryTexture::new(w, h, format, &bytes, stride).upcast();
        KNOWN.with(|k| {
            let mut k = k.borrow_mut();
            if k.all.insert(key.clone(), t.clone()).is_none() {
                k.order.push(key.clone());
            }
            if k.order.len() > REMEMBER {
                let old = k.order.remove(0);
                k.all.remove(&old);
            }
        });
        if let Some(i) = weak.upgrade().filter(|i| i.widget_name() == key) {
            i.set_paintable(Some(&t));
        }
    });
}
