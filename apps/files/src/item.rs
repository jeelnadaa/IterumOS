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
            let b = Pixbuf::from_file_at_scale(path, p * 2, p, true).ok()?;
            // Phones store pictures lying on their side.
            let b = b.apply_embedded_orientation().unwrap_or(b);
            let b = framed(&b, 9 * scale).unwrap_or(b);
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

/// Wide pictures are cut to 4:3, so they lie calmly side by side, and all get round corners.
fn framed(b: &Pixbuf, radius: i32) -> Option<Pixbuf> {
    let (w, h) = (b.width(), b.height());
    let across = if w * 3 > h * 4 { (h * 4 / 3).max(1) } else { w };
    let part = b.new_subpixbuf((w - across) / 2, 0, across, h);
    let out = part.add_alpha(false, 0, 0, 0).ok()?;
    let r = radius.min(across / 2).min(h / 2);
    for y in (0..r).chain(h - r..h) {
        for x in (0..r).chain(across - r..across) {
            let dx = f64::from(if x < r { r - x } else { x - (across - r) + 1 }) - 0.5;
            let dy = f64::from(if y < r { r - y } else { y - (h - r) + 1 }) - 0.5;
            let inside = (f64::from(r) - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            if inside < 1.0 {
                let p = out.pixel_bytes()?;
                let at = (y * out.rowstride() + x * 4) as usize;
                let a = (f64::from(*p.get(at + 3)?) * inside) as u8;
                out.put_pixel(x as u32, y as u32, *p.get(at)?, *p.get(at + 1)?, *p.get(at + 2)?, a);
            }
        }
    }
    Some(out)
}

thread_local! {
    static COUNTS: RefCell<HashMap<String, u32>> = RefCell::default();
}

pub fn things(n: u32) -> String {
    format!("{n} {}", if n == 1 { tr("thing") } else { tr("things") })
}

/// What stands below the name: how large a file is, or how much is in a folder.
pub fn show_below(l: &gtk::Label, i: &gio::FileInfo) {
    if !is_folder(i) {
        l.set_widget_name("");
        l.set_label(&size_of(i));
        return;
    }
    let f = file(i);
    // A folder changes its date when something comes or goes.
    let key = format!("{} {}", i.modification_date_time().map_or(0, |t| t.to_unix()), f.uri());
    if let Some(n) = COUNTS.with_borrow(|c| c.get(&key).copied()) {
        l.set_widget_name("");
        l.set_label(&things(n));
        return;
    }
    l.set_label("");
    l.set_widget_name(&key);
    let weak = l.downgrade();
    glib::spawn_future_local(async move {
        let n = gio::spawn_blocking(move || {
            let all =
                f.enumerate_children("standard::is-hidden", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE).ok()?;
            // More than this takes too long, and nobody counts them.
            Some(all.filter_map(Result::ok).filter(|i| !i.is_hidden()).take(10_000).count() as u32)
        });
        let Ok(Some(n)) = n.await else { return };
        COUNTS.with_borrow_mut(|c| {
            if c.len() > 5000 {
                c.clear();
            }
            c.insert(key.clone(), n);
        });
        if let Some(l) = weak.upgrade().filter(|l| l.widget_name() == key) {
            l.set_label(&things(n));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_get_a_calm_shape_and_round_corners() {
        let wide = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 400, 100).unwrap();
        wide.fill(0xFF00_00FF);
        let f = framed(&wide, 9).unwrap();
        assert_eq!((f.width(), f.height()), (133, 100));
        let p = f.read_pixel_bytes();
        let alpha = |x: i32, y: i32| p[(y * f.rowstride() + x * 4 + 3) as usize];
        assert_eq!([alpha(0, 0), alpha(132, 0), alpha(0, 99), alpha(132, 99)], [0; 4], "the corners are gone");
        assert_eq!([alpha(66, 50), alpha(66, 0), alpha(0, 50)], [255; 3], "the rest stays");
        let tall = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 60, 100).unwrap();
        assert_eq!(framed(&tall, 9).map(|f| (f.width(), f.height())), Some((60, 100)), "tall ones keep their shape");
        let dot = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 1, 1).unwrap();
        assert!(framed(&dot, 9).is_some());
    }
}
