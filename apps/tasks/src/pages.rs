// SPDX-License-Identifier: GPL-3.0-or-later
//! Performance and Startup.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{pango, prelude::*};
use iterum_system::load::size;
use iterum_system::startup::Startup;
use iterum_ui::tr;

use crate::App;
use crate::graph::{Graph, set_accent};

fn page() -> (gtk::ScrolledWindow, gtk::Box) {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(20)
        .margin_end(20)
        .build();
    (gtk::ScrolledWindow::builder().child(&b).hscrollbar_policy(gtk::PolicyType::Never).build(), b)
}

/// A card with a name, a large number, a graph and small print.
fn meter(to: &gtk::Box, name: &str, lines: usize, percent: bool) -> (gtk::Label, Graph, gtk::Label) {
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    card.add_css_class("card");
    card.add_css_class("meter");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = gtk::Label::builder().label(name).xalign(0.0).hexpand(true).valign(gtk::Align::Center).build();
    title.add_css_class("heading");
    top.append(&title);
    let number = gtk::Label::new(Some("–"));
    number.add_css_class("big");
    number.add_css_class("numbers");
    number.update_property(&[Property::Label(name)]);
    top.append(&number);
    card.append(&top);
    let g = Graph::new(lines, percent, 90);
    // The number beside it says the same, so a screen reader can skip the picture.
    g.area.set_accessible_role(gtk::AccessibleRole::Presentation);
    card.append(&g.area);
    let small = gtk::Label::builder().xalign(0.0).wrap(true).build();
    small.add_css_class("muted");
    small.add_css_class("small");
    small.add_css_class("numbers");
    card.append(&small);
    to.append(&card);
    (number, g, small)
}

pub fn performance(app: &Rc<App>) -> gtk::Widget {
    let (scroll, b) = page();
    let cpu = meter(&b, &tr("Processor"), 1, true);
    let memory = meter(&b, &tr("Memory"), 1, true);
    let disk = meter(&b, &tr("Disks"), 2, false);
    let net = meter(&b, &tr("Network"), 2, false);
    let model = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model =
        model.lines().find_map(|l| l.strip_prefix("model name")?.split_once(':')).map(|(_, m)| m.trim().to_string()).unwrap_or_default();
    set_accent(&iterum_ui::theme::look(&app.live).theme.accent);
    let live = app.live.clone();
    app.live.follow(&scroll, move |c| {
        if c.contains(&"theme") {
            set_accent(&iterum_ui::theme::look(&live).theme.accent);
        }
    });
    app.on_load(move |l| {
        let m = l.memory;
        let share = m.used as f64 / m.total.max(1) as f64 * 100.0;
        cpu.0.set_label(&format!("{:.0} %", l.cpu));
        cpu.1.push(&[l.cpu]);
        cpu.2.set_label(&format!("{model} · {} {} · {} {}", l.cores.len(), tr("cores"), l.processes.len(), tr("programs and services")));
        memory.0.set_label(&format!("{share:.0} %"));
        memory.1.push(&[share]);
        let swap = if m.swap_total > 0 { format!(" · {} {}", size(m.swap_used), tr("moved out of memory")) } else { String::new() };
        memory.2.set_label(&format!(
            "{} {} {} · {} {}{swap}",
            size(m.used),
            tr("of"),
            size(m.total),
            size(m.cached),
            tr("kept for speed, free when needed")
        ));
        disk.0.set_label(&format!("{}/s", size(l.disk_read + l.disk_write)));
        disk.1.push(&[l.disk_read as f64, l.disk_write as f64]);
        disk.2.set_label(&format!("{} {}/s · {} (- -) {}/s", tr("Read"), size(l.disk_read), tr("Written"), size(l.disk_write)));
        net.0.set_label(&format!("{}/s", size(l.received + l.sent)));
        net.1.push(&[l.received as f64, l.sent as f64]);
        net.2.set_label(&format!("{} {}/s · {} (- -) {}/s", tr("Received"), size(l.received), tr("Sent"), size(l.sent)));
    });
    scroll.upcast()
}

pub fn startup(app: &Rc<App>) -> gtk::Widget {
    let (scroll, b) = page();
    let words = gtk::Label::builder()
        .label(tr("These programs start by themselves when you log in. Switching one off doesn't remove it."))
        .xalign(0.0)
        .wrap(true)
        .build();
    words.add_css_class("muted");
    b.append(&words);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("card");
    list.update_property(&[Property::Label(&tr("Programs that start by themselves"))]);
    b.append(&list);
    let fill = {
        let (app, list) = (Rc::downgrade(app), list.clone());
        move || {
            list.remove_all();
            let all = Startup::of_this_user().list();
            if all.is_empty() {
                let l = gtk::Label::builder().label(tr("Nothing starts by itself")).margin_top(16).margin_bottom(16).build();
                l.add_css_class("muted");
                list.append(&l);
            }
            for e in all {
                let line = gtk::Box::builder().spacing(12).margin_top(8).margin_bottom(8).margin_start(12).margin_end(12).build();
                let icon = gtk::Image::builder()
                    .pixel_size(28)
                    .icon_name(if e.icon.is_empty() { "application-x-executable" } else { &e.icon })
                    .build();
                line.append(&icon);
                let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
                words.set_hexpand(true);
                words.append(&gtk::Label::builder().label(&e.name).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
                let small = gtk::Label::builder().label(&e.command).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
                small.add_css_class("muted");
                small.add_css_class("small");
                words.append(&small);
                line.append(&words);
                let switch = gtk::Switch::builder().active(e.enabled).valign(gtk::Align::Center).build();
                switch.update_property(&[Property::Label(&e.name)]);
                let (app, id) = (app.clone(), e.id.clone());
                switch.connect_active_notify(move |s| {
                    if let (Err(e), Some(a)) = (Startup::of_this_user().set(&id, s.is_active()), app.upgrade()) {
                        a.tell(&tr("This can't be changed"), &e);
                    }
                });
                line.append(&switch);
                list.append(&line);
            }
        }
    };
    // Read each time it is shown, because installing a program can add to it.
    scroll.connect_map(move |_| fill());
    scroll.upcast()
}
