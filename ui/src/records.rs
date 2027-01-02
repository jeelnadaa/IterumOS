// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of entries with settings of their own, such as shortcuts and rules.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{pango, prelude::*};
use iterum_schema::{Kind, Record, Setting, Value};

use crate::controls::{self, Editor, Get, Set, icon_button};
use crate::tr;

fn words(s: &Setting, v: &Value) -> Option<String> {
    Some(match (v, &s.kind) {
        (Value::Text(t), Kind::Choice(c)) => tr(c.iter().find(|c| c.value == t).map_or(t.as_str(), |c| c.title)),
        (Value::Text(t), _) if !t.is_empty() => t.clone(),
        (Value::Bool(true), _) => tr(s.title),
        (Value::Bool(false), _) => format!("{}: {}", tr(s.title), tr("off")),
        (Value::Int(i), _) => format!("{}: {i}", tr(s.title)),
        (Value::Float(f), _) => format!("{}: {f}", tr(s.title)),
        (Value::Gradient(g), _) => format!("{}: {}", tr(s.title), g.colors.join(" ")),
        (Value::List(l), _) => l.join(", "),
        _ => return None,
    })
}

/// A short description of an entry: its keys first, then what it sets.
fn summary(settings: &[Setting], r: &Record) -> (String, String) {
    let is_head = |s: &&Setting| s.positional;
    let head: Vec<_> = settings.iter().filter(is_head).filter_map(|s| words(s, r.get(s.key)?)).collect();
    if let Some(Value::Text(name)) = r.get("name").filter(|_| settings.iter().any(|s| s.key == "name" && !s.positional)) {
        return (head.join(" "), name.clone());
    }
    let rest: Vec<_> = settings.iter().filter(|s| !s.positional).filter_map(|s| words(s, r.get(s.key)?)).collect();
    if head.is_empty() && !rest.is_empty() {
        return (rest[0].clone(), rest[1..].join(" · "));
    }
    (head.join(" "), rest.join(" · "))
}

pub fn editor(setting: &'static Setting, settings: &'static [Setting], get: Get, set: Set) -> Editor {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let search = gtk::SearchEntry::builder().placeholder_text(tr("Search")).build();
    search.update_property(&[Property::Label(&format!("{}: {}", tr("Search"), tr(setting.title)))]);
    outer.append(&search);
    let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    controls::describe(&rows, setting);
    outer.append(&rows);
    outer.append(&adder(setting, settings, get.clone(), set.clone()));

    let texts: Rc<RefCell<Vec<String>>> = Rc::default();
    {
        let (texts, search) = (texts.clone(), search.clone());
        rows.set_filter_func(move |row| {
            let wanted = search.text().to_lowercase();
            wanted.is_empty() || texts.borrow().get(row.index() as usize).is_some_and(|t| wanted.split(' ').all(|w| t.contains(w)))
        });
    }
    {
        let rows = rows.clone();
        search.connect_search_changed(move |_| rows.invalidate_filter());
    }

    let shown: Rc<RefCell<Vec<Record>>> = Rc::default();
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let Value::Records(list) = get() else { return };
        search.set_visible(list.len() > 8);
        let old = shown.replace(list.clone());
        if old == list && rows.first_child().is_some() {
            return;
        }
        *texts.borrow_mut() = list
            .iter()
            .map(|r| {
                let (a, b) = summary(settings, r);
                format!(
                    "{a} {b} {}",
                    r.values().filter_map(|v| if let Value::Text(t) = v { Some(t.as_str()) } else { None }).collect::<Vec<_>>().join(" ")
                )
                .to_lowercase()
            })
            .collect();
        // An open entry must stay open, and keep the focus, while it is edited.
        if old.len() == list.len() {
            for (i, r) in list.iter().enumerate() {
                if old[i] != *r
                    && let Some(row) = rows.row_at_index(i as i32)
                    && let Some(b) = row.child().and_downcast::<gtk::Box>()
                    && let Some(e) = b.first_child().and_downcast::<gtk::Expander>()
                {
                    label(&e, settings, r);
                }
            }
            return;
        }
        rows.remove_all();
        for (i, r) in list.iter().enumerate() {
            rows.append(&entry(settings, i, r, &shown, &set));
        }
    });
    refresh();
    Editor { widget: outer.upcast(), refresh, wide: true }
}

fn label(e: &gtk::Expander, settings: &[Setting], r: &Record) {
    let (head, rest) = summary(settings, r);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let first = gtk::Label::builder().label(&head).xalign(0.0).width_chars(8).ellipsize(pango::EllipsizeMode::End).build();
    line.append(&first);
    let second = gtk::Label::builder().label(&rest).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
    second.add_css_class("muted");
    line.append(&second);
    e.set_label_widget(Some(&line));
    e.update_property(&[Property::Label(&format!("{head} {rest}"))]);
}

fn entry(settings: &'static [Setting], i: usize, r: &Record, shown: &Rc<RefCell<Vec<Record>>>, set: &Set) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let e = gtk::Expander::builder().hexpand(true).build();
    label(&e, settings, r);
    let (shown2, set2) = (shown.clone(), set.clone());
    // The controls are only made when needed: a hundred shortcuts would be thousands of them.
    e.connect_expanded_notify(move |e| {
        if !e.is_expanded() {
            e.set_child(gtk::Widget::NONE);
            return;
        }
        let grid = fields(
            settings,
            |_| true,
            {
                let shown = shown2.clone();
                Rc::new(move || shown.borrow().get(i).cloned().unwrap_or_default())
            },
            {
                let (shown, set) = (shown2.clone(), set2.clone());
                Rc::new(move |r| {
                    let mut all = shown.borrow().clone();
                    if let Some(old) = all.get_mut(i) {
                        *old = r;
                        set(Some(Value::Records(all)));
                    }
                })
            },
        );
        e.set_child(Some(&grid));
    });
    line.append(&e);
    let (head, rest) = summary(settings, r);
    let remove = icon_button("list-remove-symbolic", &format!("{}: {head} {rest}", tr("Remove")));
    remove.set_valign(gtk::Align::Start);
    let (shown, set) = (shown.clone(), set.clone());
    remove.connect_clicked(move |_| {
        let mut all = shown.borrow().clone();
        if i < all.len() {
            all.remove(i);
            set(Some(Value::Records(all)));
        }
    });
    line.append(&remove);
    line
}

/// One line per setting of an entry.
pub fn fields(
    settings: &'static [Setting],
    wanted: impl Fn(&Setting) -> bool,
    get: Rc<dyn Fn() -> Record>,
    set: Rc<dyn Fn(Record)>,
) -> gtk::Grid {
    let grid = gtk::Grid::builder().column_spacing(16).row_spacing(6).margin_top(8).margin_bottom(8).margin_start(20).build();
    for (at, s) in settings.iter().filter(|s| wanted(s)).enumerate() {
        let at = at as i32;
        let name = gtk::Label::builder().label(tr(s.title)).xalign(0.0).tooltip_text(tr(s.help)).build();
        grid.attach(&name, 0, at, 1, 1);
        let value: Get = {
            let get = get.clone();
            Rc::new(move || get().get(s.key).cloned().unwrap_or_else(|| s.default.clone()))
        };
        let change: Set = {
            let (get, set) = (get.clone(), set.clone());
            Rc::new(move |v| {
                let mut r = get();
                match v {
                    // Keep what identifies the entry, even when it equals the default.
                    Some(v) if v != s.default || s.positional => r.insert(s.key.into(), v),
                    _ => r.remove(s.key),
                };
                set(r);
            })
        };
        grid.attach(&controls::editor(s, value, change).widget, 1, at, 1, 1);
    }
    grid
}

/// The button that makes a new entry. What identifies it is asked first.
fn adder(setting: &'static Setting, settings: &'static [Setting], get: Get, set: Set) -> gtk::MenuButton {
    let title = format!("{}: {}", tr("Add"), tr(setting.title));
    let b = gtk::MenuButton::builder().icon_name("list-add-symbolic").tooltip_text(&title).halign(gtk::Align::Start).build();
    b.update_property(&[Property::Label(&title)]);
    let popover = gtk::Popover::new();
    b.set_popover(Some(&popover));
    popover.connect_show(move |p| {
        let new: Rc<RefCell<Record>> = Rc::default();
        // The first settings are enough to make an entry that does something.
        let first: Vec<&str> = settings.iter().filter(|s| s.positional || !s.child).map(|s| s.key).take(7).collect();
        let grid = fields(
            settings,
            |s| first.contains(&s.key),
            {
                let new = new.clone();
                Rc::new(move || new.borrow().clone())
            },
            {
                let new = new.clone();
                Rc::new(move |r| *new.borrow_mut() = r)
            },
        );
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        column.append(&grid);
        let done = gtk::Button::builder().label(tr("Add")).halign(gtk::Align::End).build();
        done.add_css_class("suggested-action");
        column.append(&done);
        let (get, set, weak) = (get.clone(), set.clone(), p.downgrade());
        done.connect_clicked(move |_| {
            if let Value::Records(mut all) = get() {
                all.push(new.borrow().clone());
                set(Some(Value::Records(all)));
            }
            if let Some(p) = weak.upgrade() {
                p.popdown();
            }
        });
        p.set_child(Some(&column));
    });
    b
}
