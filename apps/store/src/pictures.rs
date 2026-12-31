// SPDX-License-Identifier: GPL-3.0-or-later
//! The icons of programs that aren't installed. Arch has them as JPEG XL, which GTK doesn't read.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gtk::{gdk, gio, glib, prelude::*};

/// Width, height, and red, green, blue and opacity for each point.
type Points = (u32, u32, Vec<u8>);

thread_local! {
    static KNOWN: RefCell<HashMap<PathBuf, Option<gdk::Texture>>> = RefCell::default();
}

/// Shows the icon as soon as it is read. Until then there is an empty place of the same size.
pub fn show(on: &gtk::Image, file: &Path) {
    let set = |on: &gtk::Image, t: &Option<gdk::Texture>| match t {
        Some(t) => on.set_paintable(Some(t)),
        None => on.set_icon_name(Some("application-x-executable")),
    };
    if let Some(t) = KNOWN.with_borrow(|k| k.get(file).cloned()) {
        set(on, &t);
        return;
    }
    let (on, file) = (on.downgrade(), file.to_path_buf());
    glib::spawn_future_local(async move {
        let f = file.clone();
        let points = gio::spawn_blocking(move || read(&f)).await.ok().flatten();
        let t = match points {
            Some((w, h, p)) => Some(
                gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(p), w as usize * 4)
                    .upcast(),
            ),
            None => gdk::Texture::from_filename(&file).ok(),
        };
        if let Some(on) = on.upgrade() {
            set(&on, &t);
        }
        KNOWN.with_borrow_mut(|k| k.insert(file, t));
    });
}

fn read(file: &Path) -> Option<Points> {
    if file.extension().is_none_or(|e| e != "jxl") {
        return None;
    }
    points(&std::fs::read(file).ok()?)
}

fn points(data: &[u8]) -> Option<Points> {
    let image = jxl_oxide::JxlImage::builder().read(data).ok()?;
    // Icons are small. Anything else is a mistake, or worse.
    if image.width() > 1024 || image.height() > 1024 {
        return None;
    }
    let all = image.render_frame(0).ok()?.image_all_channels();
    let n = all.channels();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let out = all
        .buf()
        .chunks_exact(n)
        .flat_map(|p| match *p {
            [grey] => [byte(grey), byte(grey), byte(grey), 255],
            [grey, a] => [byte(grey), byte(grey), byte(grey), byte(a)],
            [r, g, b] => [byte(r), byte(g), byte(b), 255],
            [r, g, b, a, ..] => [byte(r), byte(g), byte(b), byte(a)],
            [] => [0; 4],
        })
        .collect();
    Some((all.width() as u32, all.height() as u32, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_icons_are_no_icons() {
        for bad in [&b""[..], b"\xff\x0a", b"\xff\x0a\x00\x00\x00\x00", b"not a picture", &[0xff; 400]] {
            assert!(points(bad).is_none());
        }
        assert!(read(Path::new("/nowhere/x.jxl")).is_none());
    }
}
