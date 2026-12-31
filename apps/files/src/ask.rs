// SPDX-License-Identifier: GPL-3.0-or-later
//! Small questions.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_ui::tr;

use crate::ops;

/// A choice of buttons. The first cancels and the last is the usual one.
pub async fn choose(parent: &impl IsA<gtk::Window>, message: &str, detail: &str, buttons: &[&str]) -> usize {
    let b: Vec<String> = buttons.iter().map(|b| tr(b)).collect();
    let d = gtk::AlertDialog::builder()
        .modal(true)
        .message(message)
        .detail(detail)
        .buttons(b)
        .cancel_button(0)
        .default_button(buttons.len() as i32 - 1)
        .build();
    d.choose_future(Some(parent)).await.unwrap_or(0).max(0) as usize
}

pub fn tell(parent: &impl IsA<gtk::Window>, message: &str, detail: &str) {
    gtk::AlertDialog::builder().modal(true).message(message).detail(detail).build().show(Some(parent));
}

type Answer = Rc<RefCell<Option<Box<dyn FnOnce(String)>>>>;

/// Asks for a name. The part before the ending is chosen, because that is what people change.
pub fn name(parent: &gtk::ApplicationWindow, title: &str, now: &str, ok: &str, done: impl FnOnce(String) + 'static) {
    let w = gtk::Window::builder().transient_for(parent).modal(true).title(title).resizable(false).default_width(420).build();
    let entry = gtk::Entry::builder().text(now).activates_default(true).build();
    entry.update_property(&[Property::Label(title)]);
    let error = gtk::Label::builder().xalign(0.0).wrap(true).build();
    error.add_css_class("bad");
    let yes = gtk::Button::with_label(ok);
    yes.add_css_class("suggested-action");
    let no = gtk::Button::with_label(&tr("Cancel"));
    let row = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    row.append(&no);
    row.append(&yes);
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_top(18)
        .margin_bottom(16)
        .margin_start(18)
        .margin_end(18)
        .build();
    page.append(&entry);
    page.append(&error);
    page.append(&row);
    w.set_child(Some(&page));
    w.set_default_widget(Some(&yes));
    let y = yes.clone();
    entry.connect_changed(move |e| {
        let bad = ops::bad_name(&e.text());
        y.set_sensitive(bad.is_none());
        error.set_label(&bad.filter(|_| !e.text().is_empty()).unwrap_or_default());
    });
    let answer: Answer = Rc::new(RefCell::new(Some(Box::new(done))));
    let (e, win) = (entry.clone(), w.clone());
    yes.connect_clicked(move |_| {
        if let Some(f) = answer.borrow_mut().take() {
            win.close();
            f(e.text().trim().to_string());
        }
    });
    let win = w.clone();
    no.connect_clicked(move |_| win.close());
    let keys = gtk::EventControllerKey::new();
    let win = w.downgrade();
    keys.connect_key_pressed(move |_, k, _, _| {
        if k == gdk::Key::Escape {
            if let Some(w) = win.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    w.add_controller(keys);
    w.present();
    entry.grab_focus();
    let end = now.rfind('.').filter(|i| *i > 0).map_or(-1, |i| now[..i].chars().count() as i32);
    entry.select_region(0, end);
}

/// Lets the user choose a program for a kind of file.
pub fn program(parent: &gtk::ApplicationWindow, kind: &str, done: impl Fn(gio::AppInfo, bool) + 'static) {
    let w = gtk::Window::builder().transient_for(parent).modal(true).title(tr("Open with")).default_width(420).default_height(480).build();
    let mut apps = gio::AppInfo::recommended_for_type(kind);
    let good = apps.len();
    for a in gio::AppInfo::all() {
        if a.should_show() && (a.supports_files() || a.supports_uris()) && !apps.iter().any(|b| b.equal(&a)) {
            apps.push(a);
        }
    }
    apps[good..].sort_by_key(|a| a.name().to_lowercase());
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).activate_on_single_click(false).build();
    list.update_property(&[Property::Label(&tr("Programs"))]);
    for a in &apps {
        let l = gtk::Box::builder().spacing(12).build();
        let image = gtk::Image::builder().pixel_size(28).build();
        match a.icon() {
            Some(i) => image.set_from_gicon(&i),
            None => image.set_icon_name(Some("application-x-executable")),
        }
        l.append(&image);
        l.append(&gtk::Label::builder().label(a.name()).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
        let row = gtk::ListBoxRow::builder().child(&l).build();
        row.update_property(&[Property::Label(&a.name())]);
        list.append(&row);
    }
    list.select_row(list.row_at_index(0).as_ref());
    let always = gtk::CheckButton::with_label(&tr("Always use it for this kind of file"));
    let ok = gtk::Button::builder().label(tr("Open")).sensitive(!apps.is_empty()).build();
    ok.add_css_class("suggested-action");
    let row = gtk::Box::builder().spacing(8).build();
    always.set_hexpand(true);
    row.append(&always);
    row.append(&ok);
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(14)
        .margin_bottom(14)
        .margin_start(14)
        .margin_end(14)
        .build();
    page.append(&gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
    page.append(&row);
    w.set_child(Some(&page));
    let go = {
        let (w, list) = (w.clone(), list.clone());
        Rc::new(move || {
            if let Some(a) = list.selected_row().and_then(|r| apps.get(r.index() as usize)) {
                w.close();
                done(a.clone(), always.is_active());
            }
        })
    };
    let g = go.clone();
    list.connect_row_activated(move |_, _| g());
    ok.connect_clicked(move |_| go());
    w.present();
}
