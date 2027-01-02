// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends files by Bluetooth: to whom, and how far it is. Files and Settings both open this.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{glib, prelude::*};
use iterum_bluetooth::{Bluetooth, Device, files};

use crate::controls::{fact, named_button};
use crate::tr;

/// Asks for the device, unless it is known, and sends the files.
pub fn files(over: Option<&gtk::Window>, all: Vec<PathBuf>, to: Option<Device>) {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        m(column.upcast_ref(), 16);
    }
    let what = match all.as_slice() {
        [one] => one.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        many => crate::tr_n("{} file", "{} files", many.len() as u32),
    };
    let head = gtk::Label::builder().label(&what).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).build();
    head.add_css_class("heading");
    column.append(&head);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("card");
    column.append(&list);
    let say = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).accessible_role(gtk::AccessibleRole::Status).build();
    column.append(&say);
    let bar = gtk::ProgressBar::builder().visible(false).build();
    bar.update_property(&[Property::Label(&tr("How much is sent"))]);
    column.append(&bar);
    let end = gtk::Button::builder().label(tr("Cancel")).halign(gtk::Align::End).build();
    column.append(&end);
    let w = gtk::Window::builder()
        .title(tr("Send by Bluetooth"))
        .modal(over.is_some())
        .default_width(420)
        .resizable(false)
        .child(&column)
        .build();
    w.set_transient_for(over);
    let stop = Rc::new(Cell::new(false));
    let s = stop.clone();
    w.connect_close_request(move |_| {
        s.set(true);
        glib::Propagation::Proceed
    });
    let weak = w.downgrade();
    end.connect_clicked(move |_| weak.upgrade().into_iter().for_each(|w| w.close()));
    w.present();

    let go: Rc<dyn Fn(Device)> = {
        let (list, say, bar, end, all) = (list.clone(), say.clone(), bar.clone(), end.clone(), Rc::new(all));
        Rc::new(move |d: Device| {
            list.set_visible(false);
            bar.set_visible(true);
            bar.set_fraction(0.0);
            say.set_visible(true);
            say.remove_css_class("bad");
            say.set_label(&format!("{} {}", tr("Say yes on the other device:"), d.name));
            let (list, say, bar, end, all, stop) = (list.clone(), say.clone(), bar.clone(), end.clone(), all.clone(), stop.clone());
            glib::spawn_future_local(async move {
                let n = all.len() as f64;
                let (b, s, name) = (bar.clone(), say.clone(), d.name.clone());
                let r = files::send(&d.address, &all, |i, w| {
                    if w.sent > 0 {
                        s.set_label(&format!("{} {name}", tr("Sending to")));
                    }
                    b.set_fraction((i as f64 + w.sent as f64 / w.size.max(1) as f64) / n);
                    !stop.get()
                })
                .await;
                match r {
                    Ok(()) => {
                        bar.set_fraction(1.0);
                        say.set_label(&format!("{} {}", tr("Everything has arrived:"), d.name));
                        end.set_label(&tr("Close"));
                    }
                    Err(e) => {
                        bar.set_visible(false);
                        say.add_css_class("bad");
                        say.set_label(&tr(&e));
                        // Perhaps another one, or the same once more.
                        list.set_visible(list.first_child().is_some());
                    }
                }
            });
        })
    };
    if let Some(d) = to {
        list.set_visible(false);
        return go(d);
    }
    let shown: Rc<RefCell<Option<Bluetooth>>> = Rc::default();
    glib::spawn_future_local(async move {
        let read = async {
            let b = Bluetooth::connect().await?;
            let s = b.read().await?;
            shown.replace(Some(b));
            let on = s.radio.as_ref().ok_or("This PC has no Bluetooth.")?.on;
            if on { Ok(s) } else { Err("Bluetooth is off.".to_string()) }
        };
        let why = match read.await {
            Ok(s) => {
                // A headset or a mouse takes no files.
                let takes = |d: &&Device| d.paired && !["audio", "input"].iter().any(|k| d.icon.starts_with(k));
                for d in s.devices.iter().filter(takes) {
                    let b = named_button(&tr("Send"), &format!("{}: {}", tr("Send"), d.name));
                    let (go, d2) = (go.clone(), d.clone());
                    b.connect_clicked(move |_| go(d2.clone()));
                    list.append(&fact(&d.name, &if d.connected { tr("Connected") } else { String::new() }, &b));
                }
                tr("There is no device for it. Pair a phone or another PC in Settings first.")
            }
            Err(e) => tr(&e),
        };
        if list.first_child().is_none() {
            list.set_visible(false);
            say.set_visible(true);
            say.set_label(&why);
        }
    });
}
