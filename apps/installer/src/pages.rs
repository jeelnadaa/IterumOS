// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages, in order: language, where, who, a last look, progress, done.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_install::answers::{self, Install, Where};
use iterum_install::disks::{Disk, Kind};
use iterum_install::plan::{NEEDED, Piece, Plan};
use iterum_install::size;
use iterum_schema::Value;
use iterum_ui::{Live, tr};

use crate::{helper, lists};

const CSS: &str = "
.big-choice { padding: 16px; border-radius: 10px; }
.big-choice:checked { border: 2px solid @it_accent_shape; background: alpha(@it_accent, 0.10); }
.installer-title { font-size: 1.7em; font-weight: 600; }
.steps label { color: @it_muted; padding: 7px 12px; }
.steps label.here { color: @it_text; font-weight: 600; border-left: 3px solid @it_accent_shape; }
.key { font-family: monospace; font-size: 1.05em; padding: 12px; background: @it_bg; border: 1px solid @it_line; border-radius: 8px; }
";

const NAMES: [&str; 4] = ["Language", "Where", "You", "Last look"];

struct Wizard {
    window: gtk::ApplicationWindow,
    live: Live,
    stack: gtk::Stack,
    steps: Vec<gtk::Label>,
    back: gtk::Button,
    next: gtk::Button,
    foot: gtk::Box,
    at: Cell<usize>,
    answers: RefCell<Install>,
    disks: RefCell<Vec<Disk>>,
    plan: RefCell<Option<Plan>>,
    /// Counts questions about a plan, so a late answer to an old one is ignored.
    round: Cell<u32>,
    changed: RefCell<Vec<Box<dyn Fn()>>>,
    sure: Cell<bool>,
}

fn page(title: &str, words: &str) -> (gtk::ScrolledWindow, gtk::Box) {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(26)
        .margin_bottom(20)
        .margin_start(32)
        .margin_end(32)
        .build();
    let t = gtk::Label::builder().label(title).xalign(0.0).wrap(true).build();
    t.add_css_class("installer-title");
    t.set_accessible_role(gtk::AccessibleRole::Heading);
    b.append(&t);
    if !words.is_empty() {
        let w = gtk::Label::builder().label(words).xalign(0.0).wrap(true).build();
        w.add_css_class("muted");
        b.append(&w);
    }
    (gtk::ScrolledWindow::builder().child(&b).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).hexpand(true).build(), b)
}

/// A control with its name above it.
fn field(to: &gtk::Box, name: &str, w: &impl IsA<gtk::Widget>) {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let l = gtk::Label::builder().label(name).xalign(0.0).build();
    b.append(&l);
    let w: &gtk::Widget = w.as_ref();
    match w.dynamic_cast_ref::<gtk::DropDown>() {
        Some(list) => iterum_ui::controls::name_list(list, name),
        None => w.update_property(&[Property::Label(name)]),
    }
    b.append(w);
    to.append(&b);
}

/// The disk as a bar, with the names below.
fn bar(pieces: &[Piece], name: &str) -> gtk::Widget {
    let all: u64 = pieces.iter().map(|p| p.size).sum::<u64>().max(1);
    let shares: Vec<(f64, bool, bool)> = pieces.iter().map(|p| (p.size as f64 / all as f64, p.new, p.free)).collect();
    let area = gtk::DrawingArea::builder().content_height(34).hexpand(true).build();
    area.set_draw_func(move |a, cx, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        let c = a.color();
        // Small pieces stay visible, and the others share what is left.
        let least = 5.0;
        let small: f64 = shares.iter().filter(|(s, ..)| s * w < least).count() as f64 * least;
        let rest: f64 = shares.iter().filter(|(s, ..)| s * w >= least).map(|(s, ..)| s).sum();
        let mut x = 0.0;
        for (share, new, free) in &shares {
            let width = if share * w < least { least } else { share / rest * (w - small) };
            cx.rectangle(x + 1.0, 0.0, (width - 2.0).max(1.0), h);
            if *new {
                cx.set_source_rgb(0.95, 0.69, 0.12);
            } else {
                cx.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), if *free { 0.08 } else { 0.32 });
            }
            let _ = cx.fill();
            x += width;
        }
    });
    let words = pieces
        .iter()
        .filter(|p| p.size > 1_000_000_000)
        .map(|p| format!("{} {}", p.name, size(p.size)))
        .collect::<Vec<_>>()
        .join("   ·   ");
    area.set_accessible_role(gtk::AccessibleRole::Img);
    area.update_property(&[Property::Label(&format!("{name}: {words}"))]);
    let b = gtk::Box::new(gtk::Orientation::Vertical, 5);
    let l = gtk::Label::builder().label(name).xalign(0.0).build();
    l.add_css_class("heading");
    b.append(&l);
    b.append(&area);
    let s = gtk::Label::builder().label(&words).xalign(0.0).wrap(true).build();
    s.add_css_class("muted");
    s.add_css_class("small");
    b.append(&s);
    b.upcast()
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

pub fn open(app: &gtk::Application, live: Live) {
    let p = gtk::CssProvider::new();
    p.load_from_string(CSS);
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    let window =
        gtk::ApplicationWindow::builder().application(app).title(tr("Install IterumOS")).default_width(880).default_height(640).build();
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::SlideLeftRight).transition_duration(180).build();
    let side =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).width_request(170).margin_top(28).margin_start(12).build();
    side.add_css_class("steps");
    let steps: Vec<gtk::Label> = NAMES.iter().map(|n| gtk::Label::builder().label(tr(n)).xalign(0.0).build()).collect();
    steps.iter().for_each(|s| side.append(s));
    let back = gtk::Button::with_mnemonic(&tr("_Back"));
    let next = gtk::Button::with_mnemonic(&tr("_Next"));
    next.add_css_class("suggested-action");
    let foot = gtk::Box::builder().spacing(10).halign(gtk::Align::End).margin_top(10).margin_bottom(16).margin_end(32).build();
    foot.append(&back);
    foot.append(&next);
    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    right.append(&stack);
    right.append(&foot);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.append(&side);
    row.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    row.append(&right);
    window.set_child(Some(&row));
    let me = Rc::new(Wizard {
        window,
        live,
        stack,
        steps,
        back,
        next,
        foot,
        at: Cell::new(0),
        answers: RefCell::new(Install { place: Where::NextTo, ..Install::default() }),
        disks: RefCell::default(),
        plan: RefCell::default(),
        round: Cell::new(0),
        changed: RefCell::default(),
        sure: Cell::new(false),
    });
    let pages = [me.language(), me.place(), me.person(), me.last_look()];
    for (i, p) in pages.iter().enumerate() {
        me.stack.add_named(p, Some(&i.to_string()));
    }
    let weak = Rc::downgrade(&me);
    me.back.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.go(m.at.get().saturating_sub(1));
        }
    });
    let weak = Rc::downgrade(&me);
    me.next.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            if m.at.get() + 1 < NAMES.len() { m.go(m.at.get() + 1) } else { m.install() }
        }
    });
    let keep = RefCell::new(Some(me.clone()));
    me.window.connect_destroy(move |_| drop(keep.take()));
    me.window.set_default_widget(Some(&me.next));
    me.go(0);
    me.window.present();
    me.read_disks();
}

impl Wizard {
    fn set(self: &Rc<Self>, f: impl FnOnce(&mut Install)) {
        f(&mut self.answers.borrow_mut());
        self.check();
    }

    fn on_change(&self, f: impl Fn() + 'static) {
        self.changed.borrow_mut().push(Box::new(f));
    }

    /// The Next button only works when this page is complete.
    fn check(&self) {
        let a = self.answers.borrow();
        let ok = match self.at.get() {
            1 => self.plan.borrow().is_some(),
            2 => a.problems().is_empty(),
            3 => self.plan.borrow().as_ref().is_some_and(|p| p.erases.is_empty() || self.sure.get()),
            _ => true,
        };
        self.next.set_sensitive(ok);
    }

    fn go(self: &Rc<Self>, to: usize) {
        self.at.set(to);
        self.stack.set_visible_child_name(&to.to_string());
        self.back.set_visible(to > 0);
        for (i, s) in self.steps.iter().enumerate() {
            if i == to { s.add_css_class("here") } else { s.remove_css_class("here") }
        }
        self.next.set_label(&if to + 1 == NAMES.len() { tr("_Install") } else { tr("_Next") });
        for f in self.changed.borrow().iter() {
            f();
        }
        self.check();
        if let Some(p) = self.stack.visible_child() {
            start_at_the_top(p);
        }
    }

    // -- 1. language

    fn language(self: &Rc<Self>) -> gtk::Widget {
        let (w, b) = page(&tr("Welcome"), &tr("Nothing on this PC changes until you say so on the last page."));
        let names: Vec<&str> = lists::LANGUAGES.iter().map(|(_, n, ..)| *n).collect();
        let language = drop_down(&names);
        field(&b, &tr("Language"), &language);
        let keyboards = lists::keyboards(&std::fs::read_to_string("/usr/share/X11/xkb/rules/base.lst").unwrap_or_default());
        let names: Vec<&str> = keyboards.iter().map(|(_, n)| n.as_str()).collect();
        let keyboard = drop_down(&names);
        field(&b, &tr("Keyboard"), &keyboard);
        let test = gtk::Entry::builder().placeholder_text(tr("Type here to try the keyboard")).build();
        field(&b, &tr("Try it"), &test);
        let zones = lists::zones(
            &std::fs::read_to_string("/usr/share/zoneinfo/tzdata.zi")
                .ok()
                .and_then(|_| std::fs::read_to_string("/usr/share/zoneinfo/zone1970.tab").ok())
                .unwrap_or_default(),
        );
        let names: Vec<&str> = zones.iter().map(String::as_str).collect();
        let zone = drop_down(&names);
        field(&b, &tr("Time zone"), &zone);

        let (me, k, z, ks, zs) = (Rc::downgrade(self), keyboard.clone(), zone.clone(), keyboards.clone(), zones.clone());
        language.connect_selected_notify(move |d| {
            let Some((code, _, keys, place)) = lists::LANGUAGES.get(d.selected() as usize) else { return };
            // What most people with this language use. Both can be changed below.
            if let Some(n) = ks.iter().position(|(c, _)| c == keys) {
                k.set_selected(n as u32);
            }
            if let Some(n) = zs.iter().position(|c| c == place) {
                z.set_selected(n as u32);
            }
            if let Some(m) = me.upgrade() {
                m.set(|a| a.language = (*code).into());
            }
        });
        let me = Rc::downgrade(self);
        keyboard.connect_selected_notify(move |d| {
            if let (Some(m), Some((code, _))) = (me.upgrade(), keyboards.get(d.selected() as usize)) {
                m.set(|a| a.keyboard = code.clone());
                // At once, so the password is typed with the same layout it is asked for later.
                if let Err(e) = m.live.set("keyboard", "layout", Some(Value::Text(code.clone()))) {
                    eprintln!("{e}");
                }
            }
        });
        let me = Rc::downgrade(self);
        zone.connect_selected_notify(move |d| {
            if let (Some(m), Some(z)) = (me.upgrade(), zones.get(d.selected() as usize)) {
                m.set(|a| a.time_zone = z.clone());
            }
        });
        // Whoever already has IterumOS on this PC may be here because it doesn't start any more.
        let to = b.downgrade();
        glib::spawn_future_local(async move {
            let there = gio::spawn_blocking(|| iterum_install::disks::read().map(|d| !iterum_install::repair::find(&d).is_empty())).await;
            if let (Ok(Ok(true)), Some(b)) = (there, to.upgrade()) {
                let words =
                    tr("IterumOS is already on this PC. If it doesn't start any more, it can be repaired, and nobody's files are touched.");
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
                line.append(&gtk::Label::builder().label(words).wrap(true).xalign(0.0).hexpand(true).build());
                let fix = iterum_ui::controls::named_button(&tr("Repair it"), &tr("Repair the IterumOS on this PC"));
                fix.connect_clicked(|_| {
                    // The same as in a terminal, because it is one: the questions are few, and its answers matter.
                    let ask = "sudo iterum-install repair; echo; read -r -p 'Enter closes this window. ' _";
                    if let Err(e) = std::process::Command::new("iterum-terminal").args(["--", "bash", "-c", ask]).spawn() {
                        eprintln!("The terminal doesn't start: {e}");
                    }
                });
                line.append(&fix);
                b.append(&line);
            }
        });
        // Start from the first language, which also sets the other two.
        language.notify("selected");
        w.upcast()
    }

    // -- 2. where

    fn read_disks(self: &Rc<Self>) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(|| helper::ask(&["disks", "--json"], "")).await.unwrap_or_else(|_| Err(String::new()));
            match r.and_then(|t| serde_json::from_str::<Vec<Disk>>(&t).map_err(|e| e.to_string())) {
                Ok(all) => {
                    let all: Vec<Disk> = all.into_iter().filter(|d| !d.live).collect();
                    let best =
                        all.iter().find(|d| d.parts.iter().any(|p| matches!(p.kind, Kind::Windows | Kind::BitLocker))).or(all.first());
                    let (path, empty) = best.map_or((String::new(), false), |d| (d.path.clone(), d.parts.is_empty()));
                    {
                        let mut a = me.answers.borrow_mut();
                        a.disk = path;
                        if empty {
                            a.place = Where::WholeDisk;
                        }
                    }
                    me.disks.replace(all);
                    for f in me.changed.borrow().iter() {
                        f();
                    }
                    me.think();
                }
                Err(e) => me.tell(&tr("The disks can't be read"), &e),
            }
        });
    }

    fn tell(&self, message: &str, detail: &str) {
        gtk::AlertDialog::builder().modal(true).message(message).detail(detail).build().show(Some(&self.window));
    }

    /// Asks the installer what would happen with these answers.
    fn think(self: &Rc<Self>) {
        let round = self.round.get() + 1;
        self.round.set(round);
        self.plan.replace(None);
        self.sure.set(false);
        self.check();
        let (me, text) = (self.clone(), helper::write(&self.answers.borrow()));
        glib::spawn_future_local(async move {
            // Dragging a slider asks only once it rests.
            glib::timeout_future(std::time::Duration::from_millis(150)).await;
            if me.round.get() != round {
                return;
            }
            let r = gio::spawn_blocking(move || helper::ask(&["plan", "--answers", "-", "--json"], &text))
                .await
                .unwrap_or_else(|_| Err(String::new()));
            if me.round.get() != round {
                return;
            }
            let r = r.and_then(|t| serde_json::from_str::<Plan>(&t).map_err(|e| e.to_string()));
            let problem = r.as_ref().err().cloned().unwrap_or_default();
            me.plan.replace(r.ok());
            PROBLEM.with(|p| p.replace(problem));
            for f in me.changed.borrow().iter() {
                f();
            }
            me.check();
        });
    }

    fn place(self: &Rc<Self>) -> gtk::Widget {
        let (w, b) = page(&tr("Where should IterumOS go?"), "");
        let disk_names = gtk::StringList::new(&[]);
        let disk = gtk::DropDown::builder().model(&disk_names).build();
        field(&b, &tr("Disk"), &disk);
        let row = gtk::Box::builder().spacing(10).homogeneous(true).build();
        let mut group: Option<gtk::ToggleButton> = None;
        let mut buttons = Vec::new();
        for (place, name, help) in [
            (Where::NextTo, tr("Next to what is there"), tr("Keeps the other system and all its files. You choose at every start.")),
            (Where::WholeDisk, tr("Use the whole disk"), tr("Erases everything on this disk.")),
            (Where::Partition, tr("Use one partition"), tr("Erases only the partition you choose.")),
        ] {
            let c = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let t = gtk::Label::builder().label(&name).wrap(true).xalign(0.0).build();
            t.add_css_class("heading");
            c.append(&t);
            let h = gtk::Label::builder().label(&help).wrap(true).xalign(0.0).yalign(0.0).vexpand(true).build();
            h.add_css_class("muted");
            h.add_css_class("small");
            c.append(&h);
            let t = gtk::ToggleButton::builder().child(&c).build();
            t.add_css_class("big-choice");
            t.update_property(&[Property::Label(&name), Property::Description(&help)]);
            t.set_group(group.as_ref());
            group.get_or_insert(t.clone());
            let me = Rc::downgrade(self);
            t.connect_toggled(move |t| {
                if let Some(m) = me.upgrade().filter(|_| t.is_active()) {
                    let was = std::mem::replace(&mut m.answers.borrow_mut().place, place);
                    if was != place {
                        for f in m.changed.borrow().iter() {
                            f();
                        }
                        m.think();
                    }
                }
            });
            row.append(&t);
            buttons.push((place, t));
        }
        b.append(&row);

        // For one partition: which one.
        let parts = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).build();
        parts.add_css_class("card");
        parts.update_property(&[Property::Label(&tr("Partitions"))]);
        b.append(&parts);
        // For next to: how much space.
        let room = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let words = gtk::Label::builder().xalign(0.0).build();
        room.append(&words);
        let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, NEEDED as f64 / 1e9 + 1.0, 100.0, 1.0);
        slider.update_property(&[Property::Label(&tr("Space for IterumOS in GB"))]);
        room.append(&slider);
        b.append(&room);
        let picture = gtk::Box::new(gtk::Orientation::Vertical, 14);
        b.append(&picture);
        let error = gtk::Label::builder().xalign(0.0).wrap(true).selectable(true).build();
        error.set_accessible_role(gtk::AccessibleRole::Alert);
        b.append(&error);

        let quiet = Rc::new(Cell::new(false));
        let (me, q) = (Rc::downgrade(self), quiet.clone());
        disk.connect_selected_notify(move |d| {
            if let Some(m) = me.upgrade().filter(|_| !q.get()) {
                let path = m.disks.borrow().get(d.selected() as usize).map(|d| d.path.clone());
                if let Some(p) = path {
                    {
                        let mut a = m.answers.borrow_mut();
                        (a.disk, a.partition, a.size) = (p, 0, String::new());
                    }
                    m.think();
                }
            }
        });
        let (me, q) = (Rc::downgrade(self), quiet.clone());
        parts.connect_row_selected(move |_, r| {
            if let (Some(m), Some(r)) = (me.upgrade().filter(|_| !q.get()), r) {
                let n = m.disk().and_then(|d| d.parts.get(r.index() as usize).map(|p| p.number));
                m.answers.borrow_mut().partition = n.unwrap_or(0);
                m.think();
            }
        });
        let (me, q) = (Rc::downgrade(self), quiet.clone());
        slider.connect_value_changed(move |s| {
            if let Some(m) = me.upgrade().filter(|_| !q.get()) {
                m.answers.borrow_mut().size = format!("{:.0}GB", s.value());
                m.think();
            }
        });

        // Everything on this page follows the answers and the plan.
        let me = Rc::downgrade(self);
        let known: RefCell<(Vec<String>, String)> = RefCell::default();
        self.on_change(move || {
            let Some(m) = me.upgrade() else { return };
            quiet.set(true);
            let (place, now, number) = {
                let a = m.answers.borrow();
                (a.place, a.disk.clone(), a.partition)
            };
            let names: Vec<String> = m.disks.borrow().iter().map(|d| format!("{}, {}  ({})", d.name, size(d.size), d.path)).collect();
            if known.borrow().0 != names {
                disk_names.splice(0, disk_names.n_items(), &names.iter().map(String::as_str).collect::<Vec<_>>());
                known.borrow_mut().0 = names;
            }
            let at = m.disks.borrow().iter().position(|d| d.path == now);
            disk.set_selected(at.map_or(gtk::INVALID_LIST_POSITION, |n| n as u32));
            for (p, b) in &buttons {
                b.set_active(*p == place);
            }
            parts.set_visible(place == Where::Partition);
            if known.borrow().1 != now {
                known.borrow_mut().1.clone_from(&now);
                parts.remove_all();
                for p in m.disk().iter().flat_map(|d| d.parts.clone()) {
                    let name = if p.label.is_empty() { format!("{:?}", p.kind) } else { p.label.clone() };
                    let l = gtk::Label::builder()
                        .label(format!("{}   {name}   {}   {}", p.number, p.fs, size(p.size)))
                        .xalign(0.0)
                        .ellipsize(pango::EllipsizeMode::End)
                        .build();
                    parts.append(&l);
                }
            }
            let row = m.disk().and_then(|d| d.parts.iter().position(|p| p.number == number && number > 0));
            parts.select_row(row.and_then(|n| parts.row_at_index(n as i32)).as_ref());
            let plan = m.plan.borrow();
            room.set_visible(place == Where::NextTo && plan.is_some());
            if let Some(p) = plan.as_ref().filter(|_| place == Where::NextTo) {
                let mine: u64 = p.after.iter().filter(|x| x.new).map(|x| x.size).sum();
                // What can be given away: free space, or everything Windows doesn't need.
                let most = p
                    .before
                    .iter()
                    .zip(&p.after)
                    .find(|(a, b)| a.name == b.name && a.size > b.size)
                    .map_or(mine, |(a, b)| (a.size - b.size).max(a.size / 2));
                words.set_label(&format!("{}: {}", tr("Space for IterumOS"), size(mine)));
                slider.set_range(NEEDED as f64 / 1e9 + 1.0, (most.max(mine) as f64 / 1e9).max(NEEDED as f64 / 1e9 + 2.0));
                slider.set_value(mine as f64 / 1e9);
            }
            clear(&picture);
            if let Some(p) = plan.as_ref() {
                picture.append(&bar(&p.before, &tr("Now")));
                picture.append(&bar(&p.after, &tr("Afterwards")));
            }
            let problem = PROBLEM.with(|p| p.borrow().clone());
            error.set_visible(plan.is_none() && !problem.is_empty());
            error.set_label(&problem);
            quiet.set(false);
        });
        w.upcast()
    }

    fn disk(&self) -> Option<Disk> {
        let now = self.answers.borrow().disk.clone();
        self.disks.borrow().iter().find(|d| d.path == now).cloned()
    }

    // -- 3. who

    fn person(self: &Rc<Self>) -> gtk::Widget {
        let (w, b) = page(&tr("Who are you?"), "");
        let entry = || gtk::Entry::builder().activates_default(true).build();
        let password = || {
            let e = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
            e.set_hexpand(true);
            e
        };
        let (full, user, pc, one, two) = (entry(), entry(), entry(), password(), password());
        field(&b, &tr("Your name"), &full);
        field(&b, &tr("Name to log in"), &user);
        field(&b, &tr("Name of this PC"), &pc);
        field(&b, &tr("Password"), &one);
        field(&b, &tr("Password again"), &two);
        pc.set_text("iterum");
        let error = gtk::Label::builder().xalign(0.0).wrap(true).build();
        error.add_css_class("bad");
        b.append(&error);
        let encrypt = gtk::CheckButton::builder().active(true).build();
        choice(
            &b,
            &encrypt,
            &tr("Encrypt the disk"),
            &tr("If the PC is lost or stolen, nobody can read your files. It asks for your password at every start."),
        );
        let auto = gtk::CheckButton::new();
        choice(
            &b,
            &auto,
            &tr("Go to the desktop without asking again"),
            &tr("With an encrypted disk this is still safe: the PC asks once when it starts."),
        );

        // The login name follows the real name until it is changed by hand.
        let by_hand = Rc::new(Cell::new(false));
        let (u, h) = (user.clone(), by_hand.clone());
        full.connect_changed(move |f| {
            if !h.get() {
                u.set_text(&answers::suggest_user(&f.text()));
                h.set(false);
            }
        });
        let h = by_hand;
        user.connect_changed(move |u| {
            if u.has_focus() || u.first_child().is_some_and(|c| c.has_focus()) {
                h.set(!u.text().is_empty());
            }
        });
        let read = {
            let me = Rc::downgrade(self);
            let (full, user, pc, one, two) = (full.clone(), user.clone(), pc.clone(), one.clone(), two.clone());
            let (encrypt, auto) = (encrypt.clone(), auto.clone());
            Rc::new(move || {
                let Some(m) = me.upgrade() else { return };
                let same = one.text() == two.text();
                m.set(|a| {
                    a.full_name = full.text().trim().into();
                    a.user = user.text().into();
                    a.pc_name = pc.text().into();
                    // Without the same password twice it isn't complete.
                    a.password = if same { one.text().into() } else { String::new() };
                    a.encrypt = encrypt.is_active();
                    a.auto_login = auto.is_active();
                });
                let wrong = if !user.text().is_empty() && answers::bad_user(&user.text()).is_some() {
                    answers::bad_user(&user.text()).map(tr)
                } else if answers::bad_pc_name(&pc.text()).is_some() {
                    answers::bad_pc_name(&pc.text()).map(tr)
                } else if !two.text().is_empty() && !same {
                    Some(tr("The passwords are different."))
                } else {
                    None
                };
                error.set_label(&wrong.unwrap_or_default());
            })
        };
        for e in [&full, &user, &pc] {
            let r = read.clone();
            e.connect_changed(move |_| r());
        }
        for e in [&one, &two] {
            let r = read.clone();
            e.connect_changed(move |_| r());
        }
        for c in [&encrypt, &auto] {
            let r = read.clone();
            c.connect_toggled(move |_| r());
        }
        w.upcast()
    }

    // -- 4. last look

    fn last_look(self: &Rc<Self>) -> gtk::Widget {
        let (w, b) = page(&tr("This will happen"), "");
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 14);
        b.append(&inside);
        let me = Rc::downgrade(self);
        self.on_change(move || {
            let Some(m) = me.upgrade().filter(|m| m.at.get() == 3) else { return };
            clear(&inside);
            m.sure.set(false);
            let plan = m.plan.borrow();
            let Some(p) = plan.as_ref() else { return };
            inside.append(&bar(&p.before, &format!("{}: {}", tr("Now"), p.disk_name)));
            inside.append(&bar(&p.after, &tr("Afterwards")));
            for (i, t) in p.words.iter().enumerate() {
                inside.append(&gtk::Label::builder().label(format!("{}.  {t}", i + 1)).xalign(0.0).wrap(true).build());
            }
            for t in &p.warnings {
                let l = gtk::Label::builder().label(t).xalign(0.0).wrap(true).build();
                l.add_css_class("muted");
                inside.append(&l);
            }
            for t in hardware() {
                let l = gtk::Label::builder().label(t).xalign(0.0).wrap(true).build();
                l.add_css_class("muted");
                inside.append(&l);
            }
            if p.erases.is_empty() {
                let l = gtk::Label::builder().label(tr("No files are lost.")).xalign(0.0).build();
                l.add_css_class("good");
                inside.append(&l);
            } else {
                let c = gtk::CheckButton::new();
                choice(&inside, &c, &tr("I know that this is erased and can't be brought back:"), &p.erases.join("\n"));
                let me = Rc::downgrade(&m);
                c.connect_toggled(move |c| {
                    if let Some(m) = me.upgrade() {
                        m.sure.set(c.is_active());
                        m.check();
                    }
                });
            }
        });
        w.upcast()
    }

    // -- 5. and 6. progress and done

    fn install(self: &Rc<Self>) {
        let (w, b) = page(&tr("Installing"), &tr("This takes a few minutes. Keep the PC plugged in, and don't switch it off."));
        let stage = gtk::Label::builder().xalign(0.0).build();
        let progress = gtk::ProgressBar::builder().show_text(true).build();
        progress.update_property(&[Property::Label(&tr("Progress"))]);
        b.append(&stage);
        b.append(&progress);
        self.stack.add_named(&w, Some("work"));
        self.stack.set_visible_child_name("work");
        self.foot.set_visible(false);
        self.steps.iter().for_each(|s| s.remove_css_class("here"));
        // Closing now would leave a half made system.
        self.window.set_deletable(false);
        let working = Rc::new(Cell::new(true));
        let k = working.clone();
        self.window.connect_close_request(move |_| if k.get() { glib::Propagation::Stop } else { glib::Propagation::Proceed });

        let news: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> = std::sync::Arc::default();
        let key: Rc<RefCell<String>> = Rc::default();
        let (n, k, on) = (news.clone(), key.clone(), working.clone());
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let some = n.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default();
            for v in some {
                if let Some(name) = v["stage"]["name"].as_str() {
                    stage.set_label(&tr(name));
                }
                if let Some(p) = v["percent"].as_u64().or(v["stage"]["percent"].as_u64()) {
                    progress.set_fraction(p as f64 / 100.0);
                }
                if let Some(r) = v["recovery-key"].as_str() {
                    *k.borrow_mut() = r.into();
                }
            }
            if on.get() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
        let (me, a) = (self.clone(), self.answers.borrow().clone());
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || {
                helper::install(&a, |v| {
                    if let Ok(mut n) = news.lock() {
                        n.push(v);
                    }
                })
            });
            let r = r.await.unwrap_or_else(|_| Err(tr("The installer stopped.")));
            // One more look, so nothing that was said last is missed.
            glib::timeout_future(std::time::Duration::from_millis(150)).await;
            working.set(false);
            me.window.set_deletable(true);
            me.end(r, &key.borrow());
        });
    }

    fn end(self: &Rc<Self>, r: Result<(), String>, key: &str) {
        let ok = r.is_ok();
        let (w, b) = if ok {
            page(&tr("IterumOS is installed"), &tr("Restart, and take the USB stick out when the screen goes dark."))
        } else {
            page(&tr("That didn't work"), &tr("What went wrong is below. A complete record is in /var/log/iterum-install.log."))
        };
        let row = gtk::Box::builder().spacing(10).margin_top(10).build();
        if let Err(e) = r {
            let l = gtk::Label::builder().label(tr(&e)).xalign(0.0).wrap(true).selectable(true).build();
            l.set_accessible_role(gtk::AccessibleRole::Alert);
            b.append(&l);
        } else {
            let restart = gtk::Button::with_mnemonic(&tr("_Restart now"));
            restart.add_css_class("suggested-action");
            restart.connect_clicked(|_| drop(std::process::Command::new("systemctl").arg("reboot").spawn()));
            if !key.is_empty() {
                let l = gtk::Label::builder()
                    .label(tr(
                        "Your recovery key. It opens the disk if you forget the password. Write it on paper; it is never shown again.",
                    ))
                    .xalign(0.0)
                    .wrap(true)
                    .build();
                b.append(&l);
                let k =
                    gtk::Label::builder().label(key).selectable(true).wrap(true).wrap_mode(pango::WrapMode::WordChar).xalign(0.0).build();
                k.add_css_class("key");
                k.update_property(&[Property::Label(&format!("{}: {key}", tr("Recovery key")))]);
                b.append(&k);
                let c = gtk::CheckButton::new();
                choice(&b, &c, &tr("I wrote it down"), "");
                restart.set_sensitive(false);
                let r = restart.clone();
                c.connect_toggled(move |c| r.set_sensitive(c.is_active()));
            }
            row.append(&restart);
        }
        let close = gtk::Button::with_label(&if ok { tr("Keep trying IterumOS") } else { tr("Close") });
        let win = self.window.clone();
        close.connect_clicked(move |_| win.close());
        row.append(&close);
        b.append(&row);
        self.stack.add_named(&w, Some("end"));
        self.stack.set_visible_child_name("end");
        start_at_the_top(w.upcast());
    }
}

thread_local! {
    /// Why there is no plan.
    static PROBLEM: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Puts the focus on the first field of a page that was just opened.
/// What in this PC won't work at once. Better said before than found out afterwards.
fn hardware() -> Vec<String> {
    use iter::drivers::{Advice, all};
    all(&iter::system::Root::to_read())
        .iter()
        .filter_map(|d| {
            let words = match d.advice {
                Advice::Fine => return None,
                Advice::Better | Advice::Older => tr("works, but slowly in games. Afterwards, Drivers in Settings offers the fast driver."),
                Advice::Old => tr("works for the desktop. NVIDIA doesn't make fast drivers for it any more."),
                Advice::Missing => tr("has no driver, so it won't work."),
            };
            Some(format!("{} {words}", d.name))
        })
        .collect()
}

fn start_at_the_top(page: gtk::Widget) {
    glib::idle_add_local_once(move || {
        // GTK may already have moved the focus into this page, and then it would go one field further.
        if let Some(root) = page.root() {
            root.set_focus(None::<&gtk::Widget>);
        }
        page.child_focus(gtk::DirectionType::TabForward);
    });
}

/// A list that can be searched by typing.
fn drop_down(names: &[&str]) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(names);
    d.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    d.set_enable_search(true);
    d.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    d
}

fn choice(to: &gtk::Box, c: &gtk::CheckButton, name: &str, help: &str) {
    let l = gtk::Box::new(gtk::Orientation::Vertical, 2);
    l.append(&gtk::Label::builder().label(name).xalign(0.0).wrap(true).build());
    if !help.is_empty() {
        let h = gtk::Label::builder().label(help).xalign(0.0).wrap(true).build();
        h.add_css_class("muted");
        h.add_css_class("small");
        l.append(&h);
    }
    c.set_child(Some(&l));
    c.update_property(&[Property::Label(name), Property::Description(help)]);
    to.append(c);
}
