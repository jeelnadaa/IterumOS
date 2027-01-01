// SPDX-License-Identifier: GPL-3.0-or-later
//! What can be added to the desktop (SPEC section 5.3): items for the bar that aren't on it, and add-ons. Each can be
//! dragged to its place, on the bar or on the wallpaper. With the keyboard, pressing it asks where it should go.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, glib, pango, prelude::*};
use iterum_components::{Addons, BarItem, Taskbar};
use iterum_runtime::{Manifest, manage, manifest};
use iterum_schema::{Choice, Value};
use iterum_ui::tr;

use crate::shell;

/// Something that can be added.
#[derive(Clone, Debug, PartialEq)]
pub enum New {
    Item(BarItem),
    Addon(String),
}

/// Where it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    /// On the bar: beside this item, before or behind it. `None` for the usual place.
    Bar(Option<(BarItem, bool)>),
    /// On the wallpaper, as shares of the screen.
    Desktop(f64, f64),
}

impl New {
    /// As it travels while it is dragged.
    fn text(&self) -> String {
        match self {
            Self::Item(i) => format!("iterum-item {}", i.as_str()),
            Self::Addon(n) => format!("iterum-addon {n}"),
        }
    }

    pub fn parse(t: &str) -> Option<Self> {
        match t.split_once(' ')? {
            ("iterum-item", i) => BarItem::parse(i).map(Self::Item),
            ("iterum-addon", n) => Some(Self::Addon(n.into())),
            _ => None,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Item(i) => BarItem::OPTIONS.iter().find(|o| o.value == i.as_str()).map_or_else(String::new, |o| tr(o.title)),
            Self::Addon(n) => addon(n).map_or_else(|| n.clone(), |m| tr(&m.title)),
        }
    }

    fn about(&self) -> String {
        match self {
            Self::Item(i) => BarItem::OPTIONS.iter().find(|o| o.value == i.as_str()).map_or_else(String::new, |o| tr(o.help)),
            Self::Addon(n) => addon(n).map_or_else(String::new, |m| tr(&m.about)),
        }
    }
}

fn addon(name: &str) -> Option<Manifest> {
    manifest::all(&manifest::folders()).into_iter().find(|m| m.name == name)
}

/// What isn't on the desktop yet. Space can be there more than once, but is nothing to look at.
pub fn left() -> Vec<New> {
    let s = shell();
    let (bar, set) = (s.live.get::<Taskbar>(), s.live.get::<Addons>());
    let items = BarItem::ALL.iter().filter(|i| **i != BarItem::Space && !bar.items.contains(i)).map(|i| New::Item(*i));
    let addons = manifest::all(&manifest::folders()).into_iter().filter(|m| !set.is_on(&m.name)).map(|m| New::Addon(m.name));
    items.chain(addons).collect()
}

/// Where an item stands in the list once it is put beside another one.
fn inserted(items: &[BarItem], new: BarItem, at: Option<(BarItem, bool)>) -> Vec<BarItem> {
    let mut all: Vec<BarItem> = items.iter().copied().filter(|i| *i != new).collect();
    let beside = at.and_then(|(i, behind)| Some(all.iter().position(|x| *x == i)? + usize::from(behind)));
    // The usual place is the start of the end of the bar, where the small things are.
    let usual = || all.iter().rposition(|i| *i == BarItem::Space).map_or(all.len(), |p| p + 1);
    let n = beside.unwrap_or_else(usual);
    all.insert(n, new);
    all
}

fn save(part: &str, key: &str, list: Vec<String>) {
    if let Err(e) = shell().live.set(part, key, Some(Value::List(list))) {
        eprintln!("{part}: {e}");
    }
}

fn save_addons(new: Addons) {
    // First what it may do and where it stands. The other way round it would begin without.
    save("addons", "allow", new.allowed);
    save("addons", "desktop", new.desktop);
    save("addons", "use", new.used);
}

/// Adds it, or moves it when it is there already. An add-on that wants something asks first.
pub fn put(new: &New, to: To, over: &gtk::Box) {
    match (new, to) {
        (New::Item(i), To::Bar(at)) => {
            let bar: Taskbar = shell().live.get();
            save("taskbar", "item", inserted(&bar.items, *i, at).iter().map(|i| i.as_str().to_string()).collect());
        }
        // An item of the bar has no meaning anywhere else. On the wallpaper there is the big clock.
        (New::Item(i), To::Desktop(..)) => {
            let part = match i {
                BarItem::Clock | BarItem::Weather => "desktop-clock",
                BarItem::Desktops => "desktop-strip",
                _ => return put(new, To::Bar(None), over),
            };
            if let Err(e) = shell().live.set(part, "enabled", Some(Value::Bool(true))) {
                eprintln!("{part}: {e}");
            }
        }
        (New::Addon(name), to) => {
            let Some(m) = addon(name) else { return };
            let set: Addons = shell().live.get();
            let at = if let To::Desktop(x, y) = to { Some((x, y)) } else { None };
            if set.is_on(name) {
                return save_addons(set.placed(name, at));
            }
            let begin = move |m: &Manifest| save_addons(manage::switched(&shell().live.get(), m, true).placed(&m.name, at));
            if m.wants.is_empty() { begin(&m) } else { ask(m, over, begin) }
        }
    }
}

fn clear(b: &gtk::Box) {
    crate::panel::clear(b);
}

fn words(b: &gtk::Box, title: &str, text: &str) {
    let t = gtk::Label::builder().label(title).xalign(0.0).wrap(true).accessible_role(gtk::AccessibleRole::Heading).build();
    t.add_css_class("heading");
    b.append(&t);
    if !text.is_empty() {
        let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
        l.add_css_class("muted");
        b.append(&l);
    }
}

/// A button under a question: its words, whether it is the main one, and what it does.
type Button = (String, bool, Box<dyn Fn()>);

/// Buttons under a question. Each closes it.
fn choices(over: &gtk::Box, list: Vec<Button>) {
    let row = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let mut first: Option<gtk::Button> = None;
    for (name, main, f) in list {
        let b = gtk::Button::with_label(&name);
        if main {
            b.add_css_class("suggested-action");
        }
        let over = over.clone();
        b.connect_clicked(move |_| {
            over.set_visible(false);
            clear(&over);
            f();
        });
        row.append(&b);
        first.get_or_insert(b);
    }
    over.append(&row);
    over.set_visible(true);
    if let Some(b) = first {
        glib::idle_add_local_once(move || {
            b.grab_focus();
        });
    }
}

/// What an add-on wants, in plain words, before it runs for the first time.
fn ask(m: Manifest, over: &gtk::Box, begin: impl Fn(&Manifest) + 'static) {
    clear(over);
    let list = m.wants.iter().map(|r| format!("• {}", tr(&r.plain()))).collect::<Vec<_>>().join("\n");
    words(over, &format!("{} {}", tr(&m.title), tr("wants to:")), &list);
    choices(over, vec![(tr("Cancel"), false, Box::new(|| {})), (tr("Allow and switch on"), true, Box::new(move || begin(&m)))]);
}

/// Where it should go, for those who don't drag.
fn where_to(new: &New, over: &gtk::Box) {
    clear(over);
    words(over, &new.title(), &new.about());
    let to = |to: To| -> Box<dyn Fn()> {
        let (new, over) = (new.clone(), over.clone());
        Box::new(move || put(&new, to, &over))
    };
    let mut list = vec![(tr("On the bar"), true, to(To::Bar(None)))];
    if matches!(new, New::Addon(_) | New::Item(BarItem::Clock | BarItem::Weather | BarItem::Desktops)) {
        list.push((tr("On the desktop"), false, to(To::Desktop(0.5, 0.35))));
    }
    list.push((tr("Cancel"), false, Box::new(|| {})));
    choices(over, list);
}

/// Lets it be dragged.
pub fn dragged(w: &impl IsA<gtk::Widget>, new: &New) {
    let from = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE).build();
    let text = new.text();
    from.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&text.to_value())));
    let shown = w.clone().upcast::<gtk::Widget>();
    from.connect_drag_begin(move |s, _| {
        s.set_icon(Some(&gtk::WidgetPaintable::new(Some(&shown))), 20, 14);
    });
    w.add_controller(from);
}

/// The row with everything that can be added. `over` is where questions appear.
pub fn row(over: &gtk::Box) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let title = gtk::Label::builder().label(tr("Add something")).xalign(0.5).build();
    title.add_css_class("heading");
    let help = gtk::Label::builder().label(tr("Drag it to the bar or to the desktop, or press it.")).xalign(0.5).wrap(true).build();
    help.add_css_class("muted");
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(6)
        .min_children_per_line(3)
        .column_spacing(4)
        .row_spacing(4)
        .build();
    flow.update_property(&[Property::Label(&tr("Add something"))]);
    all.append(&title);
    all.append(&help);
    all.append(&flow);
    let (weak, over) = (flow.downgrade(), over.clone());
    let draw = Rc::new(move || {
        let Some(flow) = weak.upgrade() else { return };
        while let Some(c) = flow.first_child() {
            flow.remove(&c);
        }
        for n in left() {
            let label = gtk::Label::builder().label(n.title()).ellipsize(pango::EllipsizeMode::None).build();
            let b = gtk::Button::builder().child(&label).tooltip_text(n.about()).build();
            b.add_css_class("flat");
            b.update_property(&[Property::Label(&n.title()), Property::Description(&n.about())]);
            dragged(&b, &n);
            let (n, over) = (n.clone(), over.clone());
            b.connect_clicked(move |_| where_to(&n, &over));
            flow.insert(&b, -1);
        }
    });
    draw();
    shell().live.follow(&flow, move |changed| {
        if changed.iter().any(|c| ["taskbar", "addons"].contains(c)) {
            draw();
        }
    });
    all.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use BarItem::*;

    #[test]
    fn an_item_lands_where_it_was_dropped() {
        let bar = [Start, Apps, Space, Status, Clock];
        assert_eq!(inserted(&bar, Monitor, Some((Status, false))), [Start, Apps, Space, Monitor, Status, Clock]);
        assert_eq!(inserted(&bar, Monitor, Some((Clock, true))), [Start, Apps, Space, Status, Clock, Monitor]);
        assert_eq!(inserted(&bar, Monitor, None), [Start, Apps, Space, Monitor, Status, Clock], "the usual place");
        assert_eq!(inserted(&bar, Clock, Some((Start, false))), [Clock, Start, Apps, Space, Status], "moved, not doubled");
        assert_eq!(inserted(&[], Clock, Some((Start, false))), [Clock]);
    }

    #[test]
    fn only_our_own_things_can_be_dropped() {
        for n in [New::Item(Weather), New::Addon("world-clock".into())] {
            assert_eq!(New::parse(&n.text()), Some(n));
        }
        for t in ["", "hello", "iterum-item nonsense", "file:///etc/passwd"] {
            assert_eq!(New::parse(t), None);
        }
    }
}
