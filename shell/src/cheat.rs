// SPDX-License-Identifier: GPL-3.0-or-later
//! Every shortcut at a glance, and what it does (SPEC section 4, "Changing shortcuts"). It reads the same list that the
//! compositor works with, so one that was just added in Settings or in the file is there too.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{pango, prelude::*};
use iterum_components::keys::{self, GROUPS, group, lines, of_set, set_in_use};
use iterum_components::{Action, Bind, Shortcuts, Theme};
use iterum_ipc::Do;
use iterum_schema::Choice;
use iterum_ui::keys::{caps, is_mac, sign, spoken, title};
use iterum_ui::tr;

use crate::panel::{Menu, Place, clear};
use crate::shell;

/// How wide a card is at least. The longest line of the ready-made sets fits into it.
const WIDE: i32 = 340;
/// The list of groups beside them.
const SIDE: i32 = 212;
const OWN: &str = "Your own";

/// A line, and the words it is found by.
type Line = (gtk::Widget, String);

struct Card {
    group: &'static str,
    widget: gtk::Widget,
    lines: Vec<Line>,
}

pub struct Cheat {
    menu: Rc<Menu>,
    entry: gtk::SearchEntry,
    groups: gtk::ListBox,
    columns: gtk::Box,
    scroll: gtk::ScrolledWindow,
    none: gtk::Label,
    cards: RefCell<Vec<Card>>,
    /// The group that is looked at. Empty for all of them.
    only: Cell<&'static str>,
    across: Cell<usize>,
}

thread_local! {
    static CHEAT: RefCell<Option<Rc<Cheat>>> = const { RefCell::new(None) };
}

pub fn toggle() {
    let c = CHEAT.with_borrow_mut(|c| c.get_or_insert_with(Cheat::new).clone());
    if c.menu.is_open() {
        return c.menu.close();
    }
    c.entry.set_text("");
    c.only.set("");
    c.fill();
    c.menu.open();
    c.entry.grab_focus();
}

fn begin(b: &Bind) {
    let d = Do {
        action: b.action.as_str().to_string(),
        to: b.to.clone(),
        app: b.app.clone(),
        run: b.run.clone(),
        amount: b.amount,
        window: None,
    };
    shell().desk.act(d);
}

/// The sign and the name of a group.
fn named(sign: &str, name: &str) -> gtk::Box {
    let b = gtk::Box::builder().spacing(10).build();
    let i = gtk::Image::from_icon_name(sign);
    i.set_accessible_role(gtk::AccessibleRole::Presentation);
    b.append(&i);
    b.append(&gtk::Label::builder().label(name).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
    b
}

impl Cheat {
    fn new() -> Rc<Self> {
        let sheet = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sheet.add_css_class("sheet");
        sheet.add_css_class("cheat");
        let side = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).width_request(SIDE).build();
        side.add_css_class("cheat-side");
        let entry = gtk::SearchEntry::builder().placeholder_text(tr("Search")).build();
        entry.update_property(&[Property::Label(&tr("Search the shortcuts"))]);
        let groups = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).vexpand(true).build();
        groups.update_property(&[Property::Label(&tr("Groups"))]);
        let list = gtk::ScrolledWindow::builder().child(&groups).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let more = gtk::Button::builder().child(&named("document-edit-symbolic", &tr("Change or add"))).build();
        more.update_property(&[Property::Label(&tr("Change or add shortcuts"))]);
        side.append(&entry);
        side.append(&list);
        side.append(&more);
        let columns = gtk::Box::builder().spacing(12).homogeneous(true).valign(gtk::Align::Start).build();
        let none = gtk::Label::builder().label(tr("No shortcut does that.")).visible(false).vexpand(true).build();
        none.add_css_class("muted");
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 0);
        inside.add_css_class("cheat-cards");
        inside.append(&columns);
        inside.append(&none);
        let scroll = gtk::ScrolledWindow::builder().child(&inside).hscrollbar_policy(gtk::PolicyType::Never).hexpand(true).build();
        sheet.append(&side);
        sheet.append(&scroll);
        let menu = Menu::new(&shell().app, "shortcuts", Place::Middle, &sheet);
        menu.window.update_property(&[Property::Label(&tr("Shortcuts"))]);
        let me = Rc::new(Self {
            menu,
            entry,
            groups,
            columns,
            scroll,
            none,
            cards: RefCell::default(),
            only: Cell::new(""),
            across: Cell::new(1),
        });
        let weak = Rc::downgrade(&me);
        me.entry.connect_search_changed(move |_| {
            if let Some(m) = weak.upgrade() {
                m.look();
            }
        });
        let weak = Rc::downgrade(&me);
        me.entry.connect_activate(move |_| {
            if let Some(b) = weak.upgrade().and_then(|m| m.first()) {
                b.activate();
            }
        });
        let weak = Rc::downgrade(&me);
        me.entry.connect_stop_search(move |_| {
            if let Some(m) = weak.upgrade() {
                m.menu.close();
            }
        });
        let weak = Rc::downgrade(&me);
        me.groups.connect_row_selected(move |_, row| {
            let (Some(m), Some(row)) = (weak.upgrade(), row) else { return };
            let at = GROUPS.iter().chain([&OWN]).find(|g| **g == row.widget_name()).copied().unwrap_or("");
            if m.only.replace(at) != at {
                m.entry.set_text("");
                m.look();
            }
        });
        let weak = Rc::downgrade(&me);
        more.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.menu.close();
            }
            shell().open_settings("shortcuts");
        });
        me
    }

    fn first(&self) -> Option<gtk::Widget> {
        let cards = self.cards.borrow();
        let lines = cards.iter().filter(|c| c.widget.is_visible()).flat_map(|c| &c.lines);
        lines.filter(|(w, _)| w.is_visible()).find_map(|(w, _)| w.first_child().filter(|b| b.is::<gtk::Button>()))
    }

    fn fill(self: &Rc<Self>) {
        let live = &shell().live;
        let all = live.get::<Shortcuts>().binds;
        let set = live.with(|c| of_set(c, set_in_use(&live.get::<Theme>()))).unwrap_or_default();
        let mac = is_mac(live);
        let real: Vec<&Bind> = all.iter().filter(|b| b.action != Action::None).collect();
        // The user's own first. They are the ones that are looked up.
        let mut parts: Vec<(&'static str, Vec<&Bind>)> = vec![(OWN, real.iter().copied().filter(|b| !set.contains(b)).collect())];
        parts.extend(GROUPS.iter().map(|g| (*g, real.iter().copied().filter(|b| set.contains(b) && group(b) == *g).collect())));
        parts.retain(|p| !p.1.is_empty());

        self.groups.remove_all();
        let row = |id: &str, sign: &str, name: &str| {
            let r = gtk::ListBoxRow::builder().child(&named(sign, name)).name(id).build();
            r.update_property(&[Property::Label(name)]);
            self.groups.append(&r);
            r
        };
        let every = row("", "view-list-symbolic", &tr("All"));
        let mut cards = Vec::new();
        for (name, list) in parts {
            let (icon, words) = sign(name);
            row(name, icon, &words);
            let inside = gtk::Box::new(gtk::Orientation::Vertical, 2);
            inside.add_css_class("cheat-card");
            inside.set_accessible_role(gtk::AccessibleRole::Group);
            inside.update_property(&[Property::Label(&words)]);
            let head = named(icon, &words);
            head.add_css_class("cheat-head");
            inside.append(&head);
            let lines: Vec<Line> = lines(list).iter().map(|l| self.line(l, mac)).collect();
            for (w, _) in &lines {
                inside.append(w);
            }
            cards.push(Card { group: name, widget: inside.upcast(), lines });
        }
        self.cards.replace(cards);
        // As large as the screen allows, and the same size whatever is looked for.
        let screen = shell().desk.active_screen();
        let (wide, high) = shell().desk.state().screens.iter().find(|x| x.name == screen).map_or((1280, 720), |x| (x.usable.2, x.usable.3));
        let across = ((wide - SIDE - 120) / (WIDE + 12)).clamp(1, 3);
        self.across.set(across as usize);
        self.scroll.set_size_request(across * (WIDE + 12) + 20, (high - 120).clamp(320, 720));
        self.groups.select_row(Some(&every));
        self.look();
    }

    /// What it does on the left, and every way to do it on the right.
    fn line(self: &Rc<Self>, l: &keys::Line, mac: bool) -> Line {
        let (words, ways, does) = match l {
            keys::Line::Same(x) => (title(&x[0]), x.iter().map(|b| b.keys.clone()).collect::<Vec<_>>(), Some(x[0].clone())),
            keys::Line::Numbers(x) => {
                let (a, z) = (&x[0], &x[x.len() - 1]);
                let last = z.keys.rsplit('+').next().unwrap_or_default();
                let name = title(a).replacen(&a.to, &format!("{} – {}", a.to, z.to), 1);
                (name, vec![format!("{} – {last}", a.keys)], None)
            }
        };
        let name = gtk::Label::builder().label(&words).xalign(0.0).hexpand(true).wrap(true).wrap_mode(pango::WrapMode::Word).build();
        let long = ways.iter().map(|k| k.matches('+').count() + 1).sum::<usize>() > 4;
        let keys = gtk::Box::builder()
            .orientation(if long { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal })
            .spacing(if long { 4 } else { 6 })
            .valign(gtk::Align::Center)
            .build();
        for (i, k) in ways.iter().enumerate() {
            let c = caps(k, mac);
            c.set_halign(gtk::Align::End);
            if i > 0 {
                // Without it two ways look like one with many keys.
                let or = gtk::Label::new(Some(&tr("or")));
                or.add_css_class("muted");
                or.add_css_class("cheat-or");
                if long {
                    c.prepend(&or);
                } else {
                    keys.append(&or);
                }
            }
            keys.append(&c);
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&name);
        row.append(&keys);
        let said: Vec<String> = ways.iter().map(|k| spoken(k, mac)).collect();
        let binds = match l {
            keys::Line::Same(x) | keys::Line::Numbers(x) => x,
        };
        let found_by: Vec<String> = binds.iter().map(|b| format!("{} {} {}", title(b), spoken(&b.keys, mac), b.keys)).collect();
        let found_by = found_by.join(" ").to_lowercase();
        let label = format!("{words}, {}", said.join(&format!(" {} ", tr("or"))));
        let Some(b) = does else {
            // Which of the numbers is meant only the keys can say.
            row.add_css_class("cheat-line");
            row.add_css_class("cheat-numbers");
            row.set_accessible_role(gtk::AccessibleRole::Group);
            row.update_property(&[Property::Label(&label)]);
            return (row.upcast(), found_by);
        };
        let w = gtk::Button::builder().child(&row).build();
        w.add_css_class("flat");
        w.add_css_class("cheat-line");
        w.update_property(&[Property::Label(&label)]);
        let me = Rc::downgrade(self);
        w.connect_clicked(move |_| {
            if let Some(m) = me.upgrade() {
                m.menu.close();
            }
            // The menu itself is the one thing it can't do for somebody who is in it.
            if b.action != Action::Shortcuts {
                begin(&b);
            }
        });
        w.set_hexpand(true);
        let pencil = gtk::Button::from_icon_name("document-edit-symbolic");
        pencil.add_css_class("flat");
        pencil.add_css_class("cheat-pencil");
        pencil.set_valign(gtk::Align::Center);
        pencil.set_tooltip_text(Some(&tr("Change")));
        pencil.update_property(&[Property::Label(&format!("{}: {words}", tr("Change")))]);
        let me = Rc::downgrade(self);
        pencil.connect_clicked(move |_| {
            if let Some(m) = me.upgrade() {
                m.menu.close();
            }
            let mut c = iterum_ui::alone::command("iterum-settings");
            c.args(["shortcuts", &words]);
            crate::apps::spawn(c);
        });
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        both.add_css_class("cheat-both");
        both.append(&w);
        both.append(&pencil);
        (both.upcast(), found_by)
    }

    /// Shows the group that is chosen, or whatever fits the words. Every word has to be in it somewhere, in any order:
    /// "win e" finds the keys, "next desktop" what they do.
    fn look(&self) {
        let text = self.entry.text().to_lowercase().replace('+', " ");
        let words: Vec<&str> = text.split_whitespace().collect();
        if !words.is_empty() && !self.only.get().is_empty() {
            // Looking for something means everywhere.
            self.only.set("");
            self.groups.select_row(self.groups.row_at_index(0).as_ref());
        }
        let only = self.only.get();
        let keys_meant = words.iter().any(|w| ["win", "cmd", "super", "ctrl", "alt", "shift"].contains(w));
        let mut shown = Vec::new();
        for c in self.cards.borrow().iter() {
            let mut n = 0;
            for (w, found_by) in &c.lines {
                let on = words.iter().all(|t| {
                    // With a key that is held, a letter is a key as well, and not how a word begins.
                    let whole = keys_meant && t.chars().count() == 1;
                    found_by.split([' ', '+', ',']).any(|p| if whole { p == *t } else { p.starts_with(t) })
                });
                w.set_visible(on);
                n += usize::from(on);
            }
            let on = n > 0 && (only.is_empty() || only == c.group);
            c.widget.set_visible(on);
            c.widget.unparent();
            if on {
                shown.push((c.widget.clone(), n + 2));
            }
        }
        clear(&self.columns);
        // Each card goes where the least is so far, so the columns end at about the same height. An empty column stays, or
        // the last card that is found would be as wide as the whole menu.
        let n = self.across.get();
        let columns: Vec<gtk::Box> = (0..n).map(|_| gtk::Box::new(gtk::Orientation::Vertical, 12)).collect();
        let mut high = vec![0; n];
        for (w, lines) in &shown {
            let at = (0..n).min_by_key(|i| high[*i]).unwrap_or(0);
            columns[at].append(w);
            high[at] += lines;
        }
        columns.iter().for_each(|c| self.columns.append(c));
        self.none.set_visible(shown.is_empty());
        self.columns.set_visible(!shown.is_empty());
        self.scroll.vadjustment().set_value(0.0);
    }
}
