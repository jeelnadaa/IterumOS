// SPDX-License-Identifier: GPL-3.0-or-later
//! What a child may use, and how long. The same as `iter people limit`.

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iter::limits::{self, Left, Limits, Now};
use iter::people::Person;
use iter::system::Root;
use iterum_ui::controls::{fact, icon_button};
use iterum_ui::{tr, tr_n};

use crate::look::card;

/// What stands in the line of a person, or nothing without limits.
pub fn summary(id: &str) -> Option<String> {
    let root = Root::to_read();
    let l = limits::of(&root, id);
    if l.is_empty() {
        return None;
    }
    Some(match Now::read().map(|n| l.left(&limits::used(&root, id), &n)) {
        Ok(Left::Minutes(m)) => tr_n("One minute left today", "{} minutes left today", m),
        Ok(Left::Used) => tr("The time for today is used up."),
        Ok(Left::NotNow(from)) => format!("{} {}", tr("The PC can be used again from"), limits::clock(from)),
        _ => tr("Limited"),
    })
}

fn switch(name: &str, on: bool) -> gtk::Switch {
    let s = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
    s.update_property(&[Property::Label(name)]);
    s
}

/// A time as people write it: `1:30`, `90m` or `2h`.
fn read_time(t: &str) -> Option<u32> {
    let t = t.trim();
    let m = match t.split_once(':') {
        Some((h, m)) => h.trim().parse::<u32>().ok()? * 60 + m.trim().parse::<u32>().ok().filter(|m| *m < 60)?,
        // A number alone is meant as hours, as on a clock.
        None => t.parse::<u32>().ok().map(|h| h * 60).or_else(|| limits::span(t).ok())?,
    };
    (m <= 1440).then_some(m)
}

fn time(name: &str, minutes: u32) -> gtk::Entry {
    let e = gtk::Entry::builder().text(limits::clock(minutes)).width_chars(5).max_width_chars(6).valign(gtk::Align::Center).build();
    e.update_property(&[Property::Label(name)]);
    e.connect_changed(|e| if read_time(&e.text()).is_some() { e.remove_css_class("bad") } else { e.add_css_class("bad") });
    e
}

/// A switch with a field that only counts while it is on.
fn with(s: &gtk::Switch, fields: &[&gtk::Widget]) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for f in fields {
        s.bind_property("active", *f, "sensitive").sync_create().build();
        b.append(*f);
    }
    b.append(s);
    b
}

/// Opens the window for one person. `run` gets the words behind `iter people`.
pub fn open(window: Option<&gtk::Window>, p: &Person, run: impl Fn(Vec<String>) + 'static) {
    let old = limits::of(&Root::to_read(), &p.id);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        m(column.upcast_ref(), 16);
    }
    let run = std::rc::Rc::new(run);
    let w = gtk::Window::builder().title(format!("{}: {}", tr("Limits"), p.name)).modal(true).default_width(560).build();
    w.set_transient_for(window);

    let week = switch(&tr("Time a day"), old.day.is_some());
    let day = time(&tr("Time a day"), old.day.unwrap_or(120));
    let other = switch(&tr("Another time at the weekend"), old.weekend.is_some());
    let weekend = time(&tr("Time at the weekend"), old.weekend.unwrap_or(180));
    let when = switch(&tr("Only at these hours"), old.hours.is_some());
    let (a, b) = old.hours.unwrap_or((420, 1200));
    let (from, to) = (time(&tr("From"), a), time(&tr("Until"), b));
    column.append(&card([
        fact(
            &tr("Time a day"),
            &tr("In hours and minutes. Then the screen locks, and everything stays open behind it"),
            &with(&week, &[day.upcast_ref()]),
        ),
        fact(&tr("Another time at the weekend"), "", &with(&other, &[weekend.upcast_ref()])),
        fact(&tr("Only at these hours"), "", &with(&when, &[from.upcast_ref(), to.upcast_ref()])),
    ]));
    let family = switch(&tr("Only websites fit for children"), old.family);
    column.append(&card([fact(
        &tr("Only websites fit for children"),
        &tr("Sites for adults and dangerous ones aren't found. Names are looked up at Cloudflare for Families. A VPN gets around it"),
        &family,
    )]));

    let blocked = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    blocked.add_css_class("card");
    let list: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::new(old.blocked.clone().into());
    let row = {
        let (blocked, list) = (blocked.clone(), list.clone());
        move |name: &str| {
            let x = icon_button("list-remove-symbolic", &format!("{}: {name}", tr("Allow again")));
            let r = fact(name, &tr("Can't be opened"), &x);
            let (b, l, n, r2) = (blocked.clone(), list.clone(), name.to_string(), r.clone());
            x.connect_clicked(move |_| {
                l.borrow_mut().retain(|x| *x != n);
                b.remove(&r2);
            });
            blocked.insert(&r, blocked.observe_children().n_items() as i32 - 1);
        }
    };
    let add = gtk::DropDown::builder().enable_search(true).valign(gtk::Align::Center).build();
    add.set_expression(Some(&gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    add.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    blocked.append(&fact(&tr("Close a program"), &tr("Its name, or search for it"), &add));
    old.blocked.iter().for_each(|b| row(b));
    column.append(&blocked);
    // The list of what is installed takes a moment.
    glib::spawn_future_local({
        let (add, list) = (add.clone(), list.clone());
        async move {
            let all = gio::spawn_blocking(iter::packages::installed).await.unwrap_or_default();
            let names: Vec<String> = all.into_iter().map(|p| p.id).collect();
            add.set_model(Some(&gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>())));
            add.set_selected(gtk::INVALID_LIST_POSITION);
            iterum_ui::controls::name_list(&add, &tr("Close a program"));
            add.connect_selected_notify(move |d| {
                let Some(n) = names.get(d.selected() as usize) else { return };
                if !list.borrow().contains(n) {
                    list.borrow_mut().push(n.clone());
                    row(n);
                }
                let d = d.clone();
                // While it tells of a choice it takes no other.
                glib::idle_add_local_once(move || d.set_selected(gtk::INVALID_LIST_POSITION));
            });
        }
    });

    let says = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    says.add_css_class("bad");
    column.append(&says);
    let why = move |t: &str| {
        says.set_label(t);
        says.set_visible(true);
    };
    let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    if old.day.is_some() || old.weekend.is_some() || old.hours.is_some() {
        let more = gtk::Button::with_label(&tr("30 minutes more today"));
        let (run, id, win) = (run.clone(), p.id.clone(), w.downgrade());
        more.connect_clicked(move |_| {
            run(["more", &id, "30m"].map(String::from).into());
            win.upgrade().into_iter().for_each(|w| w.close());
        });
        ends.append(&more);
    }
    let cancel = gtk::Button::with_label(&tr("Cancel"));
    let save = gtk::Button::with_label(&tr("Save"));
    save.add_css_class("suggested-action");
    ends.append(&cancel);
    ends.append(&save);
    column.append(&ends);
    let win = w.downgrade();
    cancel.connect_clicked(move |_| win.upgrade().into_iter().for_each(|w| w.close()));
    let (id, win) = (p.id.clone(), w.downgrade());
    save.connect_clicked(move |_| {
        let on = |s: &gtk::Switch, f: &gtk::Entry| if s.is_active() { read_time(&f.text()).map(Some) } else { Some(None) };
        let (Some(day), Some(weekend), Some(from), Some(to)) = (on(&week, &day), on(&other, &weekend), on(&when, &from), on(&when, &to))
        else {
            return why(&tr("A time is written like 1:30."));
        };
        let hours = from.zip(to);
        if hours.is_some_and(|(a, b)| a >= b) {
            return why(&tr("The end has to come after the beginning."));
        }
        let new = Limits { day, weekend, hours, family: family.is_active(), blocked: list.borrow().clone() };
        if new != old {
            run(words(&id, &old, &new));
        }
        win.upgrade().into_iter().for_each(|w| w.close());
    });
    let scroll = gtk::ScrolledWindow::builder()
        .child(&column)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(620)
        .build();
    w.set_child(Some(&scroll));
    w.present();
}

/// The command that makes the new limits of the old ones.
fn words(id: &str, old: &Limits, new: &Limits) -> Vec<String> {
    let mut all = vec!["limit".to_string(), id.to_string()];
    if new.is_empty() {
        all.push("off".into());
        return all;
    }
    let time = |m: Option<u32>| m.map_or("off".into(), |m| format!("{m}m"));
    let hours = new.hours.map_or("off".into(), |(a, b)| format!("{}-{}", limits::clock(a), limits::clock(b)));
    let mut add = |k: &str, v: String| all.extend([k.to_string(), v]);
    add("day", time(new.day));
    add("weekend", time(new.weekend));
    add("hours", hours);
    add("websites", if new.family { "family" } else { "all" }.into());
    new.blocked.iter().filter(|b| !old.blocked.contains(b)).for_each(|b| add("block", b.clone()));
    old.blocked.iter().filter(|b| !new.blocked.contains(b)).for_each(|b| add("allow", b.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_write_them() {
        for (t, want) in [
            ("1:30", Some(90)),
            (" 20:00", Some(1200)),
            ("2", Some(120)),
            ("90m", Some(90)),
            ("1h15m", Some(75)),
            ("1:75", None),
            ("", None),
            ("25", None),
            ("soon", None),
        ] {
            assert_eq!(read_time(t), want, "{t}");
        }
    }

    #[test]
    fn the_window_says_what_the_command_understands() {
        let old = Limits { day: Some(60), blocked: vec!["steam".into(), "gimp".into()], ..Limits::default() };
        let new = Limits {
            day: Some(95),
            hours: Some((420, 1230)),
            family: true,
            blocked: vec!["gimp".into(), "org.x.Game".into()],
            ..Limits::default()
        };
        let w = words("kim", &old, &new);
        let said: Vec<&str> = w[2..].iter().map(String::as_str).collect();
        assert_eq!(limits::change(old, &said).unwrap(), new);
        assert_eq!(words("kim", &new, &Limits::default()), ["limit", "kim", "off"]);
    }
}
