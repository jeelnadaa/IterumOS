// SPDX-License-Identifier: GPL-3.0-or-later
//! Choosing a wallpaper by looking at it.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gdk_pixbuf, gio, glib, prelude::*};
use iterum_components::{Wallpaper, palette};
use iterum_schema::Value;

use crate::controls::{Editor, Get, Set};
use crate::{Live, theme, tr};

/// The names people see. In the order of the palettes: cool, warm, instruments.
fn title(name: &str) -> String {
    match name {
        "silk" => tr("Silk"),
        "snow" => tr("Snow"),
        "moonrise" => tr("Moonrise"),
        "apricot" => tr("Apricot"),
        "dune" => tr("Dune"),
        "evening" => tr("Evening"),
        "cello" => tr("Cello"),
        "piano" => tr("Piano"),
        "horn" => tr("Horn"),
        other => other.into(),
    }
}

/// The wallpapers that come with the system as small pictures, and the box for an own file below.
pub fn wallpapers(live: &Live, get: Get, set: Set, own: Editor) -> Editor {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .column_spacing(10)
        .row_spacing(10)
        .min_children_per_line(3)
        .max_children_per_line(5)
        .build();
    flow.update_property(&[Property::Label(&tr("Wallpapers"))]);
    let quiet = Rc::new(std::cell::Cell::new(false));
    let mut lead: Option<gtk::ToggleButton> = None;
    let mut buttons = Vec::new();
    for name in palette::names() {
        let words = title(name);
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).width_request(96).height_request(84).build();
        picture.add_css_class("paper");
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        column.append(&picture);
        column.append(&gtk::Label::builder().label(&words).xalign(0.0).margin_start(2).build());
        let b = gtk::ToggleButton::builder().child(&column).build();
        b.add_css_class("flat");
        b.add_css_class("paper-choice");
        b.update_property(&[Property::Label(&words)]);
        b.set_group(lead.as_ref());
        lead.get_or_insert_with(|| b.clone());
        let (set, quiet, l) = (set.clone(), quiet.clone(), live.clone());
        b.connect_toggled(move |b| {
            if b.is_active() && !quiet.get() {
                l.end_preview();
                set(Some(Value::Text(name.into())));
            }
        });
        crate::try_on::on(live, &b, move || vec![crate::try_on::change("wallpaper", "picture", Value::Text(name.into()))]);
        flow.insert(&b, -1);
        buttons.push((name, b, picture));
    }
    // None of ours is chosen when an own picture is.
    let none = gtk::ToggleButton::new();
    none.set_group(lead.as_ref());
    all.append(&flow);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    line.append(&gtk::Label::builder().label(tr("Your own picture")).xalign(0.0).hexpand(true).build());
    line.append(&own.widget);
    all.append(&line);
    let shown = std::cell::Cell::new(None);
    let live = live.clone();
    let refresh = Rc::new(move || {
        let now = match get() {
            Value::Text(t) => t,
            _ => String::new(),
        };
        quiet.set(true);
        match buttons.iter().find(|(n, ..)| *n == now) {
            Some((_, b, _)) => b.set_active(true),
            None => none.set_active(true),
        }
        quiet.set(false);
        (own.refresh)();
        let dark = theme::is_dark(&live.get());
        if shown.replace(Some(dark)) != Some(dark) {
            for (name, _, picture) in &buttons {
                load(picture, name, dark);
            }
        }
    });
    Editor { widget: all.upcast(), refresh, wide: true }
}

/// Reads a picture small and beside the main work, so the page opens at once.
fn load(to: &gtk::Picture, name: &'static str, dark: bool) {
    let set = Wallpaper { picture: name.into(), ..Wallpaper::default() };
    let Some(file) = palette::file(&set, dark) else { return };
    let to = to.downgrade();
    glib::spawn_future_local(async move {
        let read = gio::spawn_blocking(move || {
            let p = gdk_pixbuf::Pixbuf::from_file_at_scale(file, 320, 200, false).ok()?;
            Some((p.read_pixel_bytes(), p.width(), p.height(), p.rowstride(), p.has_alpha()))
        });
        if let (Ok(Some((bytes, w, h, row, alpha))), Some(to)) = (read.await, to.upgrade()) {
            let format = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
            to.set_paintable(Some(&gdk::MemoryTexture::new(w, h, format, &bytes, row as usize)));
        }
    });
}
