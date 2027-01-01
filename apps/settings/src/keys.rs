// SPDX-License-Identifier: GPL-3.0-or-later
//! Shortcuts by sight (SPEC section 4, "Changing shortcuts"): a keyboard that shows what is in use, every shortcut with
//! its keys to press anew, the sets, and the user's own. It edits the same list as `shortcuts.kdl`.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_components::keys::{GROUPS, Step, change, group, in_use, moved, of_set, own, reset, set_in_use, step, step_text, taken};
use iterum_components::{Action, Bind, Shortcuts, Theme, Trigger};
use iterum_schema::Choice;
use iterum_ui::controls::{describe, fact, icon_button, name_list, programs, records_keys};
use iterum_ui::keys::{caps, is_mac, no_good, sets, sign, spoken, title};
use iterum_ui::{Live, tr};

use crate::look::card;

/// The rows of a keyboard, as far as shortcuts use them: what is written in the file, and how wide the key is.
const ROWS: [&[(&str, i32)]; 6] = [
    &[
        ("Esc", 2),
        ("F1", 2),
        ("F2", 2),
        ("F3", 2),
        ("F4", 2),
        ("F5", 2),
        ("F6", 2),
        ("F7", 2),
        ("F8", 2),
        ("F9", 2),
        ("F10", 2),
        ("F11", 2),
        ("F12", 2),
        ("Print", 3),
    ],
    &[
        ("`", 2),
        ("1", 2),
        ("2", 2),
        ("3", 2),
        ("4", 2),
        ("5", 2),
        ("6", 2),
        ("7", 2),
        ("8", 2),
        ("9", 2),
        ("0", 2),
        ("-", 2),
        ("=", 2),
        ("Backspace", 3),
    ],
    &[
        ("Tab", 3),
        ("Q", 2),
        ("W", 2),
        ("E", 2),
        ("R", 2),
        ("T", 2),
        ("Y", 2),
        ("U", 2),
        ("I", 2),
        ("O", 2),
        ("P", 2),
        ("[", 2),
        ("]", 2),
        ("\\", 2),
    ],
    &[("A", 2), ("S", 2), ("D", 2), ("F", 2), ("G", 2), ("H", 2), ("J", 2), ("K", 2), ("L", 2), (";", 2), ("'", 2), ("Enter", 4)],
    &[("Z", 2), ("X", 2), ("C", 2), ("V", 2), ("B", 2), ("N", 2), ("M", 2), (",", 2), (".", 2), ("/", 2), ("Up", 2), ("Delete", 3)],
    &[("Space", 12), ("Left", 2), ("Down", 2), ("Right", 2), ("Home", 3), ("End", 3)],
];
const HELD: [&str; 4] = ["Super", "Ctrl", "Alt", "Shift"];

struct Page {
    live: Live,
    top: gtk::Box,
    board: gtk::Box,
    list: gtk::Box,
    search: gtk::SearchEntry,
    held: RefCell<Vec<&'static str>>,
}

thread_local! {
    static FIRST: RefCell<String> = RefCell::default();
}

/// What the page searches for when it opens the next time.
pub fn look_for(words: Option<&str>) {
    FIRST.set(words.unwrap_or_default().into());
}

pub fn page(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let new = gtk::Button::with_label(&tr("New shortcut"));
    new.add_css_class("suggested-action");
    new.set_valign(gtk::Align::Center);
    let p = Rc::new(Page {
        live: live.clone(),
        top: gtk::Box::new(gtk::Orientation::Vertical, 12),
        board: gtk::Box::new(gtk::Orientation::Vertical, 4),
        list: gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).accessible_role(gtk::AccessibleRole::Group).build(),
        search: gtk::SearchEntry::builder().placeholder_text(tr("Search the shortcuts")).build(),
        held: RefCell::new(vec!["Super"]),
    });
    p.search.update_property(&[Property::Label(&tr("Search the shortcuts"))]);
    // The list is what changes this setting, so it has its name and help like every other control.
    if let Ok((_, s)) = live.with(|c| c.find("shortcuts", "bind")) {
        describe(&p.list, s);
    }
    all.append(&card([
        fact(&tr("Set"), &tr("Another theme never changes them"), &sets(live)),
        fact(&tr("Your own"), &tr("Opens a program, runs a command or does anything the desktop can"), &new),
    ]));
    all.append(&iterum_ui::keys::offer(live));
    all.append(&p.top);
    let keyboard = gtk::Box::new(gtk::Orientation::Vertical, 10);
    keyboard.add_css_class("card");
    keyboard.add_css_class("keyboard");
    keyboard.append(&p.holds());
    keyboard.append(&p.board);
    all.append(&keyboard);
    all.append(&p.search);
    all.append(&p.list);
    p.search.set_text(&FIRST.with_borrow(String::clone));
    // The page may be made twice while it opens, and after that the words are used up.
    glib::idle_add_local_once(|| FIRST.set(String::new()));
    p.draw();
    let me = p.clone();
    new.connect_clicked(move |b| me.make(b, None));
    let me = p.clone();
    p.search.connect_search_changed(move |_| me.draw_list());
    let me = p.clone();
    live.follow(&all, move |changed| {
        if changed.iter().any(|c| ["shortcuts", "theme", "keyboard"].contains(c)) {
            me.draw();
        }
    });
    all.upcast()
}

impl Page {
    fn now(&self) -> Vec<Bind> {
        self.live.get::<Shortcuts>().binds
    }

    fn set(&self) -> Vec<Bind> {
        let t = self.live.get::<Theme>();
        self.live.with(|c| of_set(c, set_in_use(&t))).unwrap_or_default()
    }

    fn save(&self, all: &[Bind]) {
        if let Err(e) = self.live.apply(&tr("Shortcuts"), &[change(all)]) {
            eprintln!("shortcuts: {e}");
        }
    }

    fn draw(self: &Rc<Self>) {
        while let Some(c) = self.top.first_child() {
            self.top.remove(&c);
        }
        let (set, now) = (self.set(), self.now());
        let mine = own(&set, &now).count() + taken(&set, &now).count();
        if mine > 0 {
            let b = gtk::Button::with_label(&tr("Reset all"));
            b.set_valign(gtk::Align::Center);
            let me = self.clone();
            b.connect_clicked(move |_| me.save(&me.set()));
            let help = iterum_ui::tr_n("One is different from the set", "{} are different from the set", mine as u32);
            self.top.append(&card([fact(&tr("Changed by you"), &help, &b)]));
        }
        self.draw_board();
        self.draw_list();
    }

    /// Which keys are held, for the keyboard below.
    fn holds(self: &Rc<Self>) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let l = gtk::Label::builder().label(tr("Together with")).margin_end(6).build();
        l.add_css_class("muted");
        row.append(&l);
        let mac = is_mac(&self.live);
        for k in HELD {
            let b = gtk::ToggleButton::builder().child(&caps(k, mac)).active(self.held.borrow().contains(&k)).build();
            b.add_css_class("flat");
            b.update_property(&[Property::Label(&spoken(k, mac))]);
            let me = self.clone();
            b.connect_toggled(move |b| {
                me.held.borrow_mut().retain(|h| *h != k);
                if b.is_active() {
                    me.held.borrow_mut().push(k);
                }
                me.draw_board();
            });
            row.append(&b);
        }
        row.upcast()
    }

    fn with_held(&self, key: &str) -> String {
        let held = self.held.borrow();
        let all: Vec<&str> = HELD.iter().copied().filter(|h| held.contains(h)).chain([key]).collect();
        iterum_schema::keys::normalize(&all.join("+")).unwrap_or_default()
    }

    fn draw_board(self: &Rc<Self>) {
        while let Some(c) = self.board.first_child() {
            self.board.remove(&c);
        }
        let (now, set, mac) = (self.now(), self.set(), is_mac(&self.live));
        for keys in ROWS {
            let grid = gtk::Grid::builder().column_homogeneous(true).column_spacing(4).build();
            let mut at = 0;
            for (k, wide) in keys {
                let full = self.with_held(k);
                let probe = Bind { keys: full.clone(), ..Bind::default() };
                let does = in_use(&now, &probe, None).cloned();
                let l = gtk::Label::builder().label(spoken(k, mac)).single_line_mode(true).build();
                let b = gtk::Button::builder().child(&l).build();
                b.add_css_class("board-key");
                let what = does.as_ref().map(title);
                if let Some(d) = &does {
                    b.add_css_class("used");
                    if !set.contains(d) {
                        b.add_css_class("own");
                    }
                }
                let words = what.clone().unwrap_or_else(|| tr("Free"));
                b.set_tooltip_text(Some(&format!("{}\n{words}", spoken(&full, mac))));
                b.update_property(&[Property::Label(&format!("{}: {words}", spoken(&full, mac)))]);
                let me = self.clone();
                b.connect_clicked(move |b| match &does {
                    Some(d) => me.make(b, Some(d.clone())),
                    None => me.make(b, Some(Bind { keys: full.clone(), ..Bind::default() })),
                });
                grid.attach(&b, at, 0, *wide, 1);
                at += wide;
            }
            self.board.append(&grid);
        }
    }

    fn draw_list(self: &Rc<Self>) {
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let (set, now, mac) = (self.set(), self.now(), is_mac(&self.live));
        let text = self.search.text().to_lowercase().replace('+', " ");
        let fits = |b: &&Bind| {
            let all = format!("{} {}", title(b), spoken(&b.keys, mac)).to_lowercase();
            text.split_whitespace().all(|t| all.split([' ', ',']).any(|p| p.starts_with(t)))
        };
        let real = || now.iter().filter(|b| b.action != Action::None).filter(&fits);
        let mut parts: Vec<(String, Vec<&Bind>)> = vec![(tr("Your own"), real().filter(|b| !set.contains(b)).collect())];
        parts.extend(GROUPS.iter().map(|g| (sign(g).1, real().filter(|b| set.contains(b) && group(b) == *g).collect())));
        for (name, list) in parts.into_iter().filter(|p| !p.1.is_empty()) {
            self.part(&name, list.into_iter().map(|b| self.row(b, !set.contains(b), mac)).collect());
        }
        let gone: Vec<_> = taken(&set, &now).filter(&fits).map(|b| self.row_of_gone(b)).collect();
        if !gone.is_empty() {
            self.part(&tr("Without keys"), gone);
        }
    }

    fn part(&self, name: &str, rows: Vec<gtk::ListBoxRow>) {
        let h = gtk::Label::builder().label(name).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
        h.add_css_class("heading");
        self.list.append(&h);
        self.list.append(&card(rows));
    }

    fn row(self: &Rc<Self>, b: &Bind, mine: bool, mac: bool) -> gtk::ListBoxRow {
        let words = title(b);
        let end = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
        let record = gtk::ToggleButton::builder().tooltip_text(tr("Click, then press the new keys")).valign(gtk::Align::Center).build();
        record.add_css_class("flat");
        record.update_property(&[Property::Label(&format!("{words}: {}", spoken(&b.keys, mac)))]);
        let keys = b.keys.clone();
        let (me, which, from) = (self.clone(), b.clone(), record.downgrade());
        records_keys(
            &record,
            move || caps(&keys, mac).upcast(),
            Rc::new(move |new| {
                if let Some(r) = from.upgrade() {
                    me.give(&r, &which, &new);
                }
            }),
        );
        end.append(&record);
        let button = |icon: &str, tip: String, f: Box<dyn Fn(&gtk::Button)>| {
            let x = icon_button(icon, &tip);
            x.update_property(&[Property::Label(&format!("{tip}: {words}"))]);
            x.connect_clicked(move |x| f(x));
            end.append(&x);
        };
        if mine {
            let (me, which) = (self.clone(), b.clone());
            let set = self.set();
            if set.iter().any(|s| s.same_job(b) || s.same_keys(b)) {
                button("edit-undo-symbolic", tr("Back to the set"), Box::new(move |_| me.save(&reset(&me.set(), &me.now(), &which))));
            }
            let (me, which) = (self.clone(), b.clone());
            button("document-edit-symbolic", tr("Edit"), Box::new(move |x| me.make(x, Some(which.clone()))));
        }
        let (me, which) = (self.clone(), b.clone());
        button(
            "edit-delete-symbolic",
            tr("Take the keys away"),
            Box::new(move |_| {
                let all: Vec<Bind> = me.now().into_iter().filter(|o| *o != which).collect();
                me.save(&all);
            }),
        );
        let help = match b.action {
            Action::Run => b.run.clone(),
            Action::Open => String::new(),
            _ => Action::OPTIONS.iter().find(|o| o.value == b.action.as_str()).map_or_else(String::new, |o| tr(o.help)),
        };
        fact(&words, if help == words { "" } else { &help }, &end)
    }

    /// Something of the set that no key does any more.
    fn row_of_gone(self: &Rc<Self>, b: &Bind) -> gtk::ListBoxRow {
        // Words of its own for a screen reader only count when the button has no label of its own.
        let x = gtk::Button::builder().child(&gtk::Label::new(Some(&tr("Bring back")))).build();
        x.set_valign(gtk::Align::Center);
        x.update_property(&[Property::Label(&format!("{}: {}", tr("Bring back"), title(b)))]);
        let (me, which) = (self.clone(), b.clone());
        x.connect_clicked(move |_| me.save(&reset(&me.set(), &me.now(), &which)));
        fact(&title(b), &spoken(&b.keys, is_mac(&self.live)), &x)
    }

    /// Gives something new keys. When they do something else already, it asks first.
    fn give(self: &Rc<Self>, from: &impl IsA<gtk::Widget>, which: &Bind, keys: &str) {
        if let Some(why) = no_good(keys) {
            let q = gtk::AlertDialog::builder().message(spoken(keys, is_mac(&self.live))).detail(why).modal(true).build();
            return q.show(from.root().and_downcast::<gtk::Window>().as_ref());
        }
        let now = self.now();
        let all = if now.contains(which) { now.clone() } else { now.iter().cloned().chain([which.clone()]).collect() };
        let new = Bind { keys: keys.into(), ..which.clone() };
        let Some(other) = in_use(&now, &new, Some(which)) else { return self.save(&moved(&all, which, keys)) };
        let q = gtk::AlertDialog::builder()
            .message(format!("{} {}", spoken(keys, is_mac(&self.live)), tr("already does something")))
            .detail(format!("{}: {}\n{}", tr("Now"), title(other), tr("It loses these keys if you take them.")))
            .buttons([tr("Cancel"), tr("Take the keys")])
            .cancel_button(0)
            .default_button(0)
            .modal(true)
            .build();
        let (me, which, keys) = (self.clone(), which.clone(), keys.to_string());
        q.choose(from.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |r| {
            if r == Ok(1) {
                me.save(&moved(&all, &which, &keys));
            } else {
                me.draw_list();
            }
        });
    }

    /// A window for a new one, or for changing one. `old` may only have keys yet.
    fn make(self: &Rc<Self>, from: &impl IsA<gtk::Widget>, old: Option<Bind>) {
        let begin = old.unwrap_or_default();
        let fresh = begin.action == Action::None;
        let mac = is_mac(&self.live);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).width_request(480).build();
        edges(&column, 18);

        let keys = Rc::new(RefCell::new(begin.keys.clone()));
        let record = gtk::ToggleButton::new();
        let k = keys.clone();
        let idle = move || -> gtk::Widget {
            let now = k.borrow().clone();
            if now.is_empty() { gtk::Label::new(Some(&tr("Click, then press the keys"))).upcast() } else { caps(&now, mac).upcast() }
        };
        let name = gtk::Entry::builder().text(&begin.name).placeholder_text(tr("How it is called in the menu")).width_chars(26).build();
        column.append(&card([named(&tr("Keys"), &record), named(&tr("Name"), &name)]));

        let deed = Deed::new(&begin, false);
        column.append(&deed.card);
        let steps: Rc<RefCell<Vec<Rc<Deed>>>> = Rc::default();
        let after = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let add = {
            let (steps, after) = (steps.clone(), after.clone());
            Rc::new(move |b: &Bind, wait: Option<f64>| {
                let d = Deed::new(b, true);
                if let Some(n) = wait {
                    d.kind.set_selected(WAIT);
                    d.seconds.set_value(n);
                }
                let whole = gtk::Box::new(gtk::Orientation::Vertical, 6);
                let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let l = gtk::Label::builder().label(tr("And then")).xalign(0.0).hexpand(true).build();
                l.add_css_class("heading");
                let x = icon_button("list-remove-symbolic", &tr("Leave this step out"));
                head.append(&l);
                head.append(&x);
                whole.append(&head);
                whole.append(&d.card);
                after.append(&whole);
                steps.borrow_mut().push(d.clone());
                let (steps, after) = (steps.clone(), after.clone());
                x.connect_clicked(move |_| {
                    steps.borrow_mut().retain(|s| !Rc::ptr_eq(s, &d));
                    after.remove(&whole);
                });
            })
        };
        for t in &begin.then {
            match step(t) {
                Ok(Step::Wait(n)) => add(&Bind::default(), Some(n)),
                Ok(Step::Do(b)) => add(&b, None),
                Err(e) => eprintln!("{e}"),
            }
        }
        column.append(&after);
        let more = gtk::Button::builder().label(tr("Then do something else")).halign(gtk::Align::Start).build();
        more.add_css_class("flat");
        let a = add.clone();
        more.connect_clicked(move |_| a(&Bind::default(), None));
        column.append(&more);

        // What few people need, and a file could do as well.
        let times = [
            (Trigger::Press, tr("When they are pressed")),
            (Trigger::Release, tr("When they are let go")),
            (Trigger::LongPress, tr("When they are held for half a second")),
        ];
        let when = gtk::DropDown::from_strings(&times.iter().map(|t| t.1.as_str()).collect::<Vec<_>>());
        when.set_selected(times.iter().position(|t| t.0 == begin.on).unwrap_or(0) as u32);
        let switch = |on: bool| gtk::Switch::builder().active(on).build();
        let (repeat, locked, pass, always) = (switch(begin.repeat), switch(begin.locked), switch(begin.pass), switch(begin.always));
        let mode = gtk::Entry::builder().text(&begin.mode).placeholder_text(tr("Always")).width_chars(16).build();
        let amount = gtk::SpinButton::with_range(-10000.0, 10000.0, 1.0);
        amount.set_value(begin.amount);
        let e = gtk::Expander::builder().label(tr("Advanced")).build();
        let rare = card([
            named(&tr("When"), &when),
            named(&tr("Repeats while the keys are held"), &repeat),
            named(&tr("Also works on the lock screen"), &locked),
            named(&tr("The program gets the keys too"), &pass),
            named(&tr("Works even in a program that takes all keys"), &always),
            named(&tr("Only in this mode"), &mode),
            named(&tr("How much"), &amount),
        ]);
        rare.set_margin_top(8);
        e.set_child(Some(&rare));
        column.append(&e);

        let why = gtk::Label::builder().xalign(0.0).wrap(true).accessible_role(gtk::AccessibleRole::Status).build();
        edges(&why, 12);
        let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        edges(&ends, 12);
        let cancel = gtk::Button::with_label(&tr("Cancel"));
        let save = gtk::Button::with_label(&tr("Save"));
        save.add_css_class("suggested-action");
        ends.append(&cancel);
        ends.append(&save);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&column)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(560)
            .vexpand(true)
            .build();
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.append(&scroll);
        whole.append(&why);
        whole.append(&ends);
        why.set_visible(false);
        let w = gtk::Window::builder()
            .title(if fresh { tr("New shortcut") } else { tr("Change a shortcut") })
            .modal(true)
            .child(&whole)
            .build();
        w.set_transient_for(from.root().and_downcast::<gtk::Window>().as_ref());
        let weak = w.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                w.close();
            }
        });
        let say = move |text: &str| {
            why.set_label(text);
            why.set_visible(!text.is_empty());
        };
        let (me, before, k, tell, next) = (self.clone(), (!fresh).then(|| begin.clone()), keys.clone(), say.clone(), name.clone());
        records_keys(
            &record,
            idle,
            Rc::new(move |new: String| {
                if let Some(why) = no_good(&new) {
                    return tell(&why);
                }
                let probe = Bind { keys: new.clone(), ..Bind::default() };
                let now = me.now();
                tell(&in_use(&now, &probe, before.as_ref()).map_or_else(String::new, |o| {
                    format!("{} {}. {}", tr("These keys already do:"), title(o), tr("It loses these keys if you save."))
                }));
                // What is drawn on it comes from here.
                k.replace(new);
                // A space in the name would press the button again.
                if next.text().is_empty() {
                    next.grab_focus();
                }
            }),
        );
        let (me, weak) = (self.clone(), w.downgrade());
        save.connect_clicked(move |_| {
            let text = |e: &gtk::Entry| e.text().trim().to_string();
            let keys = keys.borrow().clone();
            let then: Option<Vec<String>> = steps.borrow().iter().map(|d| d.step().map(|s| step_text(&s))).collect();
            let (Some(Step::Do(does)), Some(then), false) = (deed.step(), then, keys.is_empty()) else {
                return say(&if keys.is_empty() { tr("Press the keys for it first.") } else { tr("Say what it should do.") });
            };
            let b = Bind {
                keys,
                name: text(&name),
                on: times[when.selected() as usize % times.len()].0,
                repeat: repeat.is_active(),
                locked: locked.is_active(),
                pass: pass.is_active(),
                always: always.is_active(),
                mode: text(&mode),
                amount: amount.value(),
                then,
                ..does
            };
            // It takes the place of the one before, and the keys from whoever had them.
            let mut all = me.now();
            all.retain(|o| (fresh || *o != begin) && !o.same_keys(&b));
            all.push(b);
            me.save(&all);
            if let Some(w) = weak.upgrade() {
                w.close();
            }
        });
        w.present();
        let wait = self.fresh_keys(fresh, &record);
        glib::idle_add_local_once(wait);
    }

    /// A new one begins with the keys, if it has none yet.
    fn fresh_keys(&self, fresh: bool, record: &gtk::ToggleButton) -> impl FnOnce() + use<> {
        let b = record.clone();
        move || {
            b.grab_focus();
            if fresh && b.child().is_some_and(|c| c.is::<gtk::Label>()) {
                b.set_active(true);
            }
        }
    }
}

fn edges(w: &impl IsA<gtk::Widget>, n: i32) {
    w.set_margin_top(n);
    w.set_margin_bottom(n);
    w.set_margin_start(n);
    w.set_margin_end(n);
}

fn named(name: &str, w: &impl IsA<gtk::Widget>) -> gtk::ListBoxRow {
    match w.as_ref().downcast_ref::<gtk::DropDown>() {
        Some(d) => name_list(d, name),
        None => w.as_ref().update_property(&[Property::Label(name)]),
    }
    w.set_valign(gtk::Align::Center);
    fact(name, "", w)
}

fn chooser(words: &[String]) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(&words.iter().map(String::as_str).collect::<Vec<_>>());
    d.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<gtk::Expression>, "string")));
    d.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    d
}

const LINK: &str = "xdg-open ";
const OPEN: u32 = 0;
const SHOW: u32 = 1;
const RUN: u32 = 2;
const TYPE: u32 = 3;
const PRESS: u32 = 4;
const OTHER: u32 = 5;
/// Only between two things.
const WAIT: u32 = 6;

/// One thing that happens, chosen without knowing the words for the file.
struct Deed {
    card: gtk::ListBox,
    kind: gtk::DropDown,
    apps: Vec<gio::AppInfo>,
    app: gtk::DropDown,
    what: gtk::Entry,
    actions: Vec<Action>,
    action: gtk::DropDown,
    to: gtk::Entry,
    seconds: gtk::SpinButton,
}

impl Deed {
    fn new(b: &Bind, later: bool) -> Rc<Self> {
        // First what people mostly want, then everything the desktop can.
        let mut kinds = vec![
            tr("Open a program"),
            tr("Open a folder, file or web page"),
            tr("Run a command"),
            tr("Type a text"),
            tr("Press other keys"),
            tr("Something of the desktop"),
        ];
        if later {
            kinds.push(tr("Wait"));
        }
        let kind = chooser(&kinds);
        let apps = programs();
        let app = chooser(&apps.iter().map(|a| a.name().to_string()).collect::<Vec<_>>());
        app.set_enable_search(true);
        let what = gtk::Entry::builder().width_chars(26).build();
        let plain = [Action::None, Action::Open, Action::Run, Action::SendKeys, Action::TypeText];
        let actions: Vec<Action> = Action::ALL.iter().copied().filter(|a| !plain.contains(a)).collect();
        let words = |a: &Action| Action::OPTIONS.iter().find(|o| o.value == a.as_str()).map_or_else(String::new, |o| tr(o.title));
        let action = chooser(&actions.iter().map(words).collect::<Vec<_>>());
        action.set_enable_search(true);
        let to = gtk::Entry::builder().text(&b.to).width_chars(26).build();
        let seconds = gtk::SpinButton::with_range(0.0, 60.0, 0.5);
        seconds.set_digits(1);
        seconds.set_value(1.0);
        match b.action {
            Action::Run if b.run.starts_with(LINK) => {
                kind.set_selected(SHOW);
                let at = glib::shell_unquote(&b.run[LINK.len()..])
                    .map_or_else(|_| b.run[LINK.len()..].into(), |t| t.to_string_lossy().into_owned());
                what.set_text(&at);
            }
            Action::Run => {
                kind.set_selected(RUN);
                what.set_text(&b.run);
            }
            Action::TypeText | Action::SendKeys => {
                kind.set_selected(if b.action == Action::TypeText { TYPE } else { PRESS });
                what.set_text(&b.to);
            }
            Action::None | Action::Open => {
                let is = |a: &gio::AppInfo| a.id().is_some_and(|i| i.trim_end_matches(".desktop").eq_ignore_ascii_case(&b.app));
                app.set_selected(apps.iter().position(is).unwrap_or(0) as u32);
            }
            a => {
                kind.set_selected(OTHER);
                action.set_selected(actions.iter().position(|x| *x == a).unwrap_or(0) as u32);
            }
        }
        let rows = [
            named(&tr("What it does"), &kind),
            named(&tr("Program"), &app),
            named(&tr("What"), &what),
            named(&tr("Action"), &action),
            named(&tr("With"), &to),
            named(&tr("Seconds"), &seconds),
        ];
        let list = card(rows.iter().cloned());
        let me = Rc::new(Self { card: list, kind, apps, app, what, actions, action, to, seconds });
        let weak = Rc::downgrade(&me);
        let show = Rc::new(move || {
            let Some(d) = weak.upgrade() else { return };
            let n = d.kind.selected();
            let with = d.actions.get(d.action.selected() as usize).map_or("", |a| a.to());
            for (row, on) in
                [(1, n == OPEN), (2, (SHOW..=PRESS).contains(&n)), (3, n == OTHER), (4, n == OTHER && !with.is_empty()), (5, n == WAIT)]
            {
                rows[row].set_visible(on);
            }
            d.what.set_placeholder_text(Some(&match n {
                SHOW => tr("~/Documents or https://example.org"),
                RUN => tr("As in the terminal"),
                TYPE => tr("Such as an address you write often"),
                _ => tr("Such as Ctrl+C"),
            }));
            d.to.set_placeholder_text(Some(&tr(with)));
        });
        show();
        for d in [&me.kind, &me.action] {
            let s = show.clone();
            d.connect_selected_notify(move |_| s());
        }
        me
    }

    /// What was chosen. Nothing while something is missing.
    fn step(&self) -> Option<Step> {
        let what = self.what.text().trim().to_string();
        let mut b = Bind::default();
        match self.kind.selected() {
            OPEN => {
                b.action = Action::Open;
                b.app = self.apps.get(self.app.selected() as usize)?.id()?.trim_end_matches(".desktop").into();
            }
            WAIT => return Some(Step::Wait(self.seconds.value())),
            OTHER => {
                b.action = *self.actions.get(self.action.selected() as usize)?;
                if !b.action.to().is_empty() {
                    b.to = self.to.text().trim().into();
                }
            }
            _ if what.is_empty() => return None,
            SHOW => {
                b.action = Action::Run;
                // In quotes, so that a space or a sign of the shell in it is only that.
                let at = what.strip_prefix("~/").map_or_else(|| what.clone(), |rest| format!("{}/{rest}", glib::home_dir().display()));
                b.run = format!("{LINK}{}", glib::shell_quote(&at).to_string_lossy());
            }
            RUN => {
                b.action = Action::Run;
                b.run = what;
            }
            TYPE => {
                b.action = Action::TypeText;
                b.to = self.what.text().into();
            }
            _ => {
                b.action = Action::SendKeys;
                b.to = iterum_schema::keys::normalize(&what).ok()?;
            }
        }
        Some(Step::Do(b))
    }
}
