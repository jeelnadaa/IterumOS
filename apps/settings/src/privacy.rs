// SPDX-License-Identifier: GPL-3.0-or-later
//! Which program used what, and when, and what this PC remembers (SPEC section 10).

use gtk::{glib, prelude::*};
use iterum_system::privacy::{self, Use, What};
use iterum_ui::controls::{fact, named_button};
use iterum_ui::{tr, tr_n};

use crate::look::card;
use crate::pc;

/// The list is for looking back, and not for reading a book.
const SHOWN: usize = 40;

/// "Today, 14:05", or with the date.
fn when(t: u64) -> String {
    let (Ok(d), Ok(now)) = (glib::DateTime::from_unix_local(t as i64), glib::DateTime::now_local()) else { return String::new() };
    let clock = d.format("%H:%M").map(|t| t.to_string()).unwrap_or_default();
    if (d.year(), d.day_of_year()) == (now.year(), now.day_of_year()) {
        return format!("{}, {clock}", tr("Today"));
    }
    format!("{}, {clock}", d.format("%x").map(|t| t.to_string()).unwrap_or_default())
}

fn how_long(u: &Use) -> String {
    match u.until {
        None => tr("now"),
        Some(t) if t <= u.from + 60 => tr("less than a minute"),
        Some(t) => tr_n("one minute", "{} minutes", ((t - u.from) / 60) as u32),
    }
}

fn line(u: &Use) -> gtk::ListBoxRow {
    let (icon, what) = match u.what {
        What::Camera => ("camera-web-symbolic", tr("Camera")),
        What::Microphone => ("audio-input-microphone-symbolic", tr("Microphone")),
        What::Screen => ("video-display-symbolic", tr("Screen")),
    };
    let image = gtk::Image::builder().icon_name(icon).pixel_size(18).tooltip_text(&what).build();
    fact(&u.who, &format!("{what} · {} · {}", when(u.from), how_long(u)), &image)
}

pub fn page() -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    all.append(&pc::camera_switch());
    let title = gtk::Label::builder().label(tr("What was used")).xalign(0.0).margin_top(6).build();
    title.add_css_class("heading");
    title.set_accessible_role(gtk::AccessibleRole::Heading);
    all.append(&title);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let fill = {
        let list = list.downgrade();
        move || {
            let Some(list) = list.upgrade() else { return };
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let used = privacy::read(&privacy::file());
            if used.is_empty() {
                let l = gtk::Label::builder()
                    .label(tr("No program used the camera, the microphone or the screen."))
                    .xalign(0.0)
                    .wrap(true)
                    .build();
                l.add_css_class("muted");
                list.append(&l);
            } else {
                list.append(&card(used.iter().take(SHOWN).map(line)));
            }
        }
    };
    fill();
    all.append(&list);

    let forget = named_button(&tr("Forget"), &tr("Forget what was used"));
    forget.connect_clicked(move |_| {
        if let Err(e) = privacy::forget(&privacy::file()) {
            eprintln!("{e}");
        }
        fill();
    });
    let recent = named_button(&tr("Forget"), &tr("Forget files used lately"));
    recent.connect_clicked(|b| match gtk::RecentManager::default().purge_items() {
        Ok(_) => b.set_sensitive(false),
        Err(e) => eprintln!("{e}"),
    });
    all.append(&card([
        fact(&tr("This list"), &tr("It stays on this PC, and is forgotten after thirty days"), &forget),
        fact(&tr("Files used lately"), &tr("The Start menu and programs offer them again"), &recent),
        fact(
            &tr("Nothing is sent"),
            &tr("IterumOS has no account, no ads, and tells nobody what you do"),
            &gtk::Image::from_icon_name("object-select-symbolic"),
        ),
    ]));
    all.upcast()
}
