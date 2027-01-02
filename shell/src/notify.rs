// SPDX-License-Identifier: GPL-3.0-or-later
//! Notifications, the notification centre and the calendar.
//!
//! Follows the freedesktop.org rules (`org.freedesktop.Notifications`), so every
//! Linux program can use it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};
use iterum_components::{Corner, Edge as Side, Notifications};
use iterum_ui::{Live, tr};

use crate::panel::{self, Menu, Place, clear, heading, mark};
use crate::shell;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const INTERFACE: &str = r#"<node><interface name="org.freedesktop.Notifications">
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="Notify"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u" direction="in"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
<signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
<signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
</interface></node>"#;
/// The most that are kept. A program gone wild can't fill the memory.
const KEEP: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    id: u32,
    app: String,
    icon: String,
    title: String,
    text: String,
    /// Pairs of a name and the words to show.
    actions: Vec<(String, String)>,
    /// 0 low, 1 normal, 2 critical.
    urgency: u8,
    /// Milliseconds, 0 for never, -1 for the usual time.
    timeout: i32,
    /// Only shown, not kept, such as "volume changed".
    passing: bool,
    entry: String,
    /// When it came, in seconds.
    at: i64,
}

type Answer = Rc<dyn Fn(&str)>;
type Follower = Box<dyn Fn(usize, bool) -> bool>;

pub struct Notes {
    all: RefCell<Vec<Note>>,
    /// What the desktop's own messages do when they are clicked.
    own: RefCell<std::collections::HashMap<u32, Answer>>,
    next: Cell<u32>,
    bus: RefCell<Option<gio::DBusConnection>>,
    popups: RefCell<Option<gtk::Window>>,
    column: gtk::Box,
    shown: RefCell<HashMap<u32, gtk::Widget>>,
    waiting: RefCell<Vec<Note>>,
    center: RefCell<Option<Rc<Menu>>>,
    list: gtk::Box,
    followers: RefCell<Vec<Follower>>,
    owner: RefCell<Option<gio::OwnerId>>,
    live: Live,
}

/// The text without markup we don't know, or none at all if it is broken.
fn safe_markup(text: &str) -> String {
    let cut: String = text.chars().take(2000).collect();
    let known = |t: &str| {
        let t = t.trim_start_matches('/').to_lowercase();
        ["b", "i", "u"].contains(&t.as_str())
    };
    // Links and pictures are left out: a notification shouldn't lead anywhere by itself.
    let mut out = String::new();
    let mut rest = cut.as_str();
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(e) => {
                let tag = &rest[i + 1..i + e];
                let name = tag.split_whitespace().next().unwrap_or("");
                if known(name) {
                    out.push('<');
                    out.push_str(name);
                    out.push('>');
                }
                rest = &rest[i + e + 1..];
            }
            None => {
                out.push_str("&lt;");
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("<br>", "\n");
    if pango::parse_markup(&out, '\0').is_ok() { out } else { glib::markup_escape_text(&cut).into() }
}

/// Whether it is quiet now. The time may pass midnight.
fn in_quiet_time(from: &str, until: &str, now: (u32, u32)) -> bool {
    let read = |t: &str| {
        t.split_once(':').and_then(|(h, m)| Some(h.trim().parse::<u32>().ok()? * 60 + m.trim().parse::<u32>().ok()?)).filter(|t| *t < 1440)
    };
    let (Some(a), Some(b)) = (read(from), read(until)) else { return false };
    let n = now.0 * 60 + now.1;
    if a <= b { (a..b).contains(&n) } else { n >= a || n < b }
}

impl Notes {
    pub fn new(live: &Live) -> Rc<Self> {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
        Rc::new(Self {
            all: RefCell::default(),
            own: RefCell::default(),
            next: Cell::new(1),
            bus: RefCell::default(),
            popups: RefCell::default(),
            column,
            shown: RefCell::default(),
            waiting: RefCell::default(),
            center: RefCell::default(),
            list,
            followers: RefCell::default(),
            owner: RefCell::default(),
            live: live.clone(),
        })
    }

    pub fn start(self: &Rc<Self>, app: &gtk::Application) {
        let w = panel::surface(app, "notifications", Layer::Overlay);
        w.set_keyboard_mode(KeyboardMode::None);
        // Around the messages lie the corner pieces when they are a part of the frame.
        let around = gtk::Grid::new();
        around.attach(&self.column, 1, 1, 1, 1);
        w.set_child(Some(&around));
        *self.popups.borrow_mut() = Some(w);
        self.make_center(app);
        let node = gio::DBusNodeInfo::for_xml(INTERFACE).expect("our own text is right");
        let me = self.clone();
        let owner = gio::bus_own_name(
            gio::BusType::Session,
            NAME,
            gio::BusNameOwnerFlags::REPLACE,
            move |bus, _| {
                *me.bus.borrow_mut() = Some(bus.clone());
                let m = me.clone();
                let info = node.lookup_interface(NAME).expect("it is in there");
                let r =
                    bus.register_object(PATH, &info).method_call(move |_, _, _, _, method, args, call| m.call(method, &args, call)).build();
                if let Err(e) = r {
                    eprintln!("Notifications don't work: {e}");
                }
            },
            |_, _| {},
            |_, _| eprintln!("Another program shows the notifications."),
        );
        *self.owner.borrow_mut() = Some(owner);
        let me = self.clone();
        std::mem::forget(self.live.on_change(move |c| {
            if c.contains(&"notifications") {
                me.tell();
            }
        }));
    }

    fn call(self: &Rc<Self>, method: &str, args: &glib::Variant, call: gio::DBusMethodInvocation) {
        match method {
            "GetCapabilities" => {
                let can: Vec<&str> = vec!["actions", "body", "body-markup", "icon-static", "persistence"];
                call.return_value(Some(&(can,).to_variant()));
            }
            "GetServerInformation" => call.return_value(Some(&("IterumOS", "IterumOS", env!("CARGO_PKG_VERSION"), "1.2").to_variant())),
            "CloseNotification" => {
                let id: u32 = args.child_value(0).get().unwrap_or(0);
                self.remove(id, 3);
                call.return_value(None);
            }
            "Notify" => {
                let text = |i: usize| args.child_value(i).get::<String>().unwrap_or_default();
                let actions: Vec<String> = args.child_value(5).get().unwrap_or_default();
                let hints = glib::VariantDict::new(Some(&args.child_value(6)));
                let old: u32 = args.child_value(1).get().unwrap_or(0);
                let id = if old > 0 { old } else { self.new_id() };
                let picture = ["image-path", "image_path"].iter().find_map(|k| hints.lookup::<String>(k).ok().flatten());
                let note = Note {
                    id,
                    app: text(0),
                    icon: picture.unwrap_or_else(|| text(2)),
                    title: text(3).chars().take(200).collect(),
                    text: safe_markup(&text(4)),
                    actions: actions.as_chunks::<2>().0.iter().map(|[k, v]| (k.clone(), v.clone())).collect(),
                    urgency: hints.lookup::<u8>("urgency").ok().flatten().unwrap_or(1).min(2),
                    timeout: args.child_value(7).get().unwrap_or(-1),
                    passing: hints.lookup::<bool>("transient").ok().flatten().unwrap_or(false),
                    entry: hints.lookup::<String>("desktop-entry").ok().flatten().unwrap_or_default(),
                    at: glib::DateTime::now_local().map_or(0, |t| t.to_unix()),
                };
                self.add(note);
                call.return_value(Some(&(id,).to_variant()));
            }
            _ => call.return_error(gio::DBusError::UnknownMethod, "There is no such method"),
        }
    }

    /// A message of the desktop itself. `f` gets the name of the button, or "default" for a click on the message.
    pub fn say(self: &Rc<Self>, icon: &str, title: &str, text: &str, buttons: &[(&str, String)], f: impl Fn(&str) + 'static) {
        let id = self.new_id();
        let mut actions: Vec<(String, String)> = buttons.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        if !actions.is_empty() {
            actions.push(("default".into(), String::new()));
            self.own.borrow_mut().insert(id, Rc::new(f));
        }
        self.add(Note {
            id,
            app: "IterumOS".into(),
            icon: icon.into(),
            title: title.chars().take(200).collect(),
            text: glib::markup_escape_text(text).into(),
            actions,
            urgency: 1,
            timeout: -1,
            at: glib::DateTime::now_local().map_or(0, |t| t.to_unix()),
            ..Note::default()
        });
    }

    fn new_id(&self) -> u32 {
        self.next.replace(self.next.get().wrapping_add(1).max(1))
    }

    pub fn is_quiet(&self) -> bool {
        let set: Notifications = self.live.get();
        let now = glib::DateTime::now_local().map_or((12, 0), |t| (t.hour() as u32, t.minute() as u32));
        set.do_not_disturb || in_quiet_time(&set.quiet_from, &set.quiet_until, now)
    }

    fn add(self: &Rc<Self>, note: Note) {
        if !note.passing {
            let mut all = self.all.borrow_mut();
            all.retain(|n| n.id != note.id);
            all.push(note.clone());
            let extra = all.len().saturating_sub(KEEP);
            all.drain(..extra);
        }
        self.tell();
        self.fill_center();
        let locked = shell().desk.state().locked;
        let hide = locked && !self.live.get::<Notifications>().on_lock_screen;
        // What is critical gets through, such as an almost empty battery.
        let set: Notifications = self.live.get();
        // Some programs say their name, others the name of their file.
        let one_of = |list: &[String]| {
            let is =
                |a: &str, b: &str| !b.is_empty() && a.trim_end_matches(".desktop").eq_ignore_ascii_case(b.trim_end_matches(".desktop"));
            list.iter().any(|p| is(p, &note.app) || is(p, &note.entry))
        };
        let quiet = self.is_quiet() && note.urgency < 2 && !one_of(&set.always);
        if quiet || hide || one_of(&set.never) {
            return;
        }
        self.pop(note);
    }

    fn pop(self: &Rc<Self>, note: Note) {
        let set: Notifications = self.live.get();
        let known = self.shown.borrow_mut().remove(&note.id);
        if let Some(w) = known {
            self.column.remove(&w);
        }
        if self.shown.borrow().len() >= set.at_once as usize {
            self.waiting.borrow_mut().push(note);
            return;
        }
        let Some(window) = self.popups.borrow().clone() else { return };
        let card = self.card(&note, true);
        card.set_size_request(set.width as i32, -1);
        let top = matches!(set.position, Corner::Top | Corner::TopLeft | Corner::TopRight);
        // The newest is closest to the corner.
        if top {
            self.column.prepend(&card)
        } else {
            self.column.append(&card)
        }
        self.shown.borrow_mut().insert(note.id, card.upcast());
        place(&window, set.position);
        window.set_monitor(panel::monitor(&shell().desk.active_screen()).as_ref());
        window.present();
        let time = match note.timeout {
            0 => return,
            _ if note.urgency == 2 => return,
            t if t > 0 => (t as u64).clamp(1500, 60_000),
            _ => u64::from(set.seconds) * 1000,
        };
        let me = self.clone();
        self.end_later(me, note.id, time);
    }

    fn end_later(&self, me: Rc<Self>, id: u32, time: u64) {
        glib::timeout_add_local_once(std::time::Duration::from_millis(time), move || {
            // Reading it takes as long as the pointer is on it.
            let hovered = me.shown.borrow().get(&id).is_some_and(|w| w.state_flags().contains(gtk::StateFlags::PRELIGHT));
            if hovered {
                me.end_later(me.clone(), id, 1000);
            } else {
                me.take_down(id);
            }
        });
    }

    /// Takes the card off the screen. It stays in the notification centre.
    fn take_down(self: &Rc<Self>, id: u32) {
        let known = self.shown.borrow_mut().remove(&id);
        if let Some(w) = known {
            self.column.remove(&w);
        }
        let next = if self.waiting.borrow().is_empty() { None } else { Some(self.waiting.borrow_mut().remove(0)) };
        if let Some(n) = next {
            self.pop(n);
        } else if self.shown.borrow().is_empty()
            && let Some(w) = self.popups.borrow().as_ref()
        {
            w.set_visible(false);
        } else if let Some(w) = self.popups.borrow().as_ref() {
            w.set_default_size(-1, -1);
        }
    }

    fn remove(self: &Rc<Self>, id: u32, reason: u32) {
        let had = self.all.borrow().iter().any(|n| n.id == id) || self.shown.borrow().contains_key(&id);
        self.all.borrow_mut().retain(|n| n.id != id);
        self.waiting.borrow_mut().retain(|n| n.id != id);
        self.take_down(id);
        self.own.borrow_mut().remove(&id);
        if had {
            self.signal("NotificationClosed", &(id, reason).to_variant());
        }
        self.tell();
        self.fill_center();
    }

    fn signal(&self, name: &str, args: &glib::Variant) {
        if let Some(b) = self.bus.borrow().as_ref() {
            let _ = b.emit_signal(None, PATH, NAME, name, Some(args));
        }
    }

    fn run(self: &Rc<Self>, note: &Note, action: &str) {
        let own = self.own.borrow().get(&note.id).cloned();
        match own {
            Some(f) => f(action),
            None => self.signal("ActionInvoked", &(note.id, action).to_variant()),
        }
        self.remove(note.id, 2);
        if let Some(c) = self.center.borrow().as_ref() {
            c.close();
        }
    }

    fn card(self: &Rc<Self>, note: &Note, popup: bool) -> gtk::Box {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        card.add_css_class("note");
        if note.urgency == 2 {
            card.add_css_class("critical");
        }
        card.set_accessible_role(if popup { gtk::AccessibleRole::Alert } else { gtk::AccessibleRole::Group });
        let s = shell();
        let app = if note.entry.is_empty() { note.app.clone() } else { s.apps.name(&note.entry) };
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let image = gtk::Image::builder().pixel_size(34).valign(gtk::Align::Start).build();
        let path = note.icon.strip_prefix("file://").unwrap_or(&note.icon);
        if path.starts_with('/') {
            image.set_from_file(Some(path));
        } else if !path.is_empty() {
            image.set_icon_name(Some(path));
        } else {
            image.set_from_gicon(&s.apps.icon(if note.entry.is_empty() { &note.app } else { &note.entry }));
        }
        image.set_tooltip_text(Some(&app));
        line.append(&image);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        words.set_hexpand(true);
        let title = gtk::Label::builder()
            .label(&note.title)
            .xalign(0.0)
            .wrap(true)
            .lines(2)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(26)
            .build();
        title.add_css_class("tile-name");
        words.append(&title);
        if !note.text.is_empty() {
            let text = gtk::Label::builder()
                .label(&note.text)
                .use_markup(true)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .lines(if popup { 4 } else { 12 })
                .ellipsize(pango::EllipsizeMode::End)
                .max_width_chars(34)
                .build();
            text.add_css_class("muted");
            text.add_css_class("note-text");
            words.append(&text);
        }
        line.append(&words);
        // The time gives way to the button that puts the message away.
        let end = gtk::Stack::builder().valign(gtk::Align::Start).hhomogeneous(false).build();
        let when = gtk::Label::new(Some(&crate::start::ago(note.at)));
        when.add_css_class("muted");
        when.add_css_class("small");
        let close = iterum_ui::controls::icon_button("window-close-symbolic", &format!("{}: {}", tr("Dismiss"), note.title));
        close.add_css_class("flat");
        close.add_css_class("away");
        let (me, id) = (Rc::downgrade(self), note.id);
        close.connect_clicked(move |_| {
            if let Some(m) = me.upgrade() {
                m.remove(id, 2);
            }
        });
        end.add_named(&when, Some("time"));
        end.add_named(&close, Some("close"));
        end.set_visible_child_name(if popup { "close" } else { "time" });
        if !popup {
            let over = gtk::EventControllerMotion::new();
            let (a, b) = (end.downgrade(), end.downgrade());
            over.connect_enter(move |_, _, _| {
                if let Some(e) = a.upgrade() {
                    e.set_visible_child_name("close");
                }
            });
            over.connect_leave(move |_| {
                if let Some(e) = b.upgrade() {
                    e.set_visible_child_name("time");
                }
            });
            card.add_controller(over);
        }
        line.append(&end);
        card.append(&line);
        let buttons: Vec<&(String, String)> = note.actions.iter().filter(|(k, _)| k != "default").collect();
        if !buttons.is_empty() {
            let row = gtk::Box::builder().spacing(8).homogeneous(true).build();
            for (key, name) in buttons {
                let b = gtk::Button::with_label(name);
                let (me, note, key) = (Rc::downgrade(self), note.clone(), key.clone());
                b.connect_clicked(move |_| {
                    if let Some(m) = me.upgrade() {
                        m.run(&note, &key);
                    }
                });
                row.append(&b);
            }
            card.append(&row);
        }
        // A click on the card itself opens what it is about.
        let click = gtk::GestureClick::new();
        let (me, note) = (Rc::downgrade(self), note.clone());
        click.connect_released(move |_, _, _, _| {
            let Some(m) = me.upgrade() else { return };
            if note.actions.iter().any(|(k, _)| k == "default") {
                m.run(&note, "default");
            } else if !note.entry.is_empty() {
                shell().click_app(&note.entry);
                m.remove(note.id, 2);
            }
        });
        line.add_controller(click);
        card
    }

    // -- the centre

    fn make_center(self: &Rc<Self>, app: &gtk::Application) {
        let sheet = gtk::Box::new(gtk::Orientation::Vertical, 12);
        sheet.add_css_class("sheet");
        sheet.add_css_class("center");
        sheet.set_size_request(shell().live.get::<iterum_components::Notifications>().list_width as i32, -1);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let title = heading(&tr("Notifications"));
        title.add_css_class("title");
        title.set_hexpand(true);
        head.append(&title);
        let clear_all = gtk::Button::with_label(&tr("Clear all"));
        clear_all.add_css_class("flat");
        clear_all.add_css_class("clear");
        // Nothing to clear, nothing to press.
        let weak = clear_all.downgrade();
        self.follow(move |n, _| weak.upgrade().map(|b| b.set_visible(n > 0)).is_some());
        let me = Rc::downgrade(self);
        clear_all.connect_clicked(move |_| {
            if let Some(m) = me.upgrade() {
                let ids: Vec<u32> = m.all.borrow().iter().map(|n| n.id).collect();
                for i in ids {
                    m.remove(i, 2);
                }
            }
        });
        head.append(&clear_all);
        sheet.append(&head);
        sheet.append(
            &gtk::ScrolledWindow::builder()
                .child(&self.list)
                .max_content_height(380)
                .propagate_natural_height(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        );
        let calendar = Month::new();
        sheet.append(&calendar.widget);
        let places = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        places.add_css_class("places");
        places.update_property(&[Property::Label(&tr("Other places"))]);
        sheet.append(&places);
        let menu = Menu::new(app, "center", Place::End, &sheet);
        menu.window.update_property(&[Property::Label(&tr("Notifications and calendar"))]);
        let weak = Rc::downgrade(self);
        let open = menu.window.downgrade();
        glib::timeout_add_seconds_local(1, {
            let (places, last) = (places.clone(), Cell::new(0));
            move || {
                let Some(w) = open.upgrade() else { return glib::ControlFlow::Break };
                let now = glib::DateTime::now_local().map_or(0, |n| n.minute());
                if w.is_visible() && last.replace(now) != now {
                    other_places(&places);
                }
                glib::ControlFlow::Continue
            }
        });
        menu.on_open(move || {
            calendar.show(0);
            other_places(&places);
            // The words for how long ago something was have to be written again.
            if let Some(m) = weak.upgrade() {
                m.fill_center();
            }
        });
        *self.center.borrow_mut() = Some(menu);
        self.fill_center();
    }

    fn fill_center(self: &Rc<Self>) {
        clear(&self.list);
        let all = self.all.borrow().clone();
        if all.is_empty() {
            let l = gtk::Label::builder().label(tr("No new notifications")).margin_top(18).margin_bottom(18).build();
            l.add_css_class("muted");
            self.list.append(&l);
        }
        for n in all.iter().rev() {
            self.list.append(&self.card(n, false));
        }
    }

    pub fn toggle_center(&self) {
        if let Some(c) = self.center.borrow().as_ref() {
            c.toggle();
        }
    }

    // -- the bell

    /// Runs `f` with the number of notifications and whether it is quiet, until it returns false.
    pub fn follow(&self, f: impl Fn(usize, bool) -> bool + 'static) {
        if f(self.all.borrow().len(), self.is_quiet()) {
            self.followers.borrow_mut().push(Box::new(f));
        }
    }

    fn tell(&self) {
        let (n, quiet) = (self.all.borrow().len(), self.is_quiet());
        self.followers.borrow_mut().retain(|f| f(n, quiet));
    }
}

/// One month, from Monday. The wheel and the arrow keys go to others.
struct Month {
    widget: gtk::Box,
    name: gtk::Label,
    days: gtk::Grid,
    away: Cell<i32>,
}

/// The days of a month: on which day of the week it begins, from 0 for Monday, and how many there are.
fn shape(year: i32, month: i32) -> (i32, i32) {
    let first = glib::DateTime::from_local(year, month, 1, 12, 0, 0.0);
    let next = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let after = glib::DateTime::from_local(next.0, next.1, 1, 12, 0, 0.0);
    match (first, after) {
        (Ok(a), Ok(b)) => (a.day_of_week() - 1, ((b.to_unix() - a.to_unix() + 43_200) / 86_400) as i32),
        _ => (0, 30),
    }
}

impl Month {
    fn new() -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
        widget.add_css_class("month");
        widget.set_focusable(true);
        let name = gtk::Label::builder().xalign(0.0).build();
        name.add_css_class("tile-name");
        let days = gtk::Grid::builder().column_homogeneous(true).build();
        widget.append(&name);
        widget.append(&days);
        let me = Rc::new(Self { widget, name, days, away: Cell::new(0) });
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE);
        let weak = Rc::downgrade(&me);
        wheel.connect_scroll(move |_, _, dy| {
            if let Some(m) = weak.upgrade() {
                m.show(m.away.get() + if dy > 0.0 { 1 } else { -1 });
            }
            glib::Propagation::Stop
        });
        me.widget.add_controller(wheel);
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&me);
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            let by = match key {
                Key::Left | Key::Page_Up => -1,
                Key::Right | Key::Page_Down => 1,
                _ => return glib::Propagation::Proceed,
            };
            if let Some(m) = weak.upgrade() {
                m.show(m.away.get() + by);
            }
            glib::Propagation::Stop
        });
        me.widget.add_controller(keys);
        me
    }

    /// The month `away` months from now.
    fn show(&self, away: i32) {
        self.away.set(away);
        clear(&self.days);
        let Ok(now) = glib::DateTime::now_local() else { return };
        let months = now.year() * 12 + now.month() - 1 + away;
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
        let Ok(first) = glib::DateTime::from_local(year, month, 1, 12, 0, 0.0) else { return };
        let name = first.format("%OB %Y").map(String::from).unwrap_or_default();
        self.name.set_label(&name);
        self.widget.update_property(&[Property::Label(&format!("{}: {name}", tr("Calendar")))]);
        let set = shell().live.get::<iterum_components::Clocks>();
        let first_day = set.first_day.after_monday(&language());
        for d in 0..7 {
            // 5 January 2026 is a Monday.
            let l = glib::DateTime::from_local(2026, 1, 5 + (d + first_day) % 7, 12, 0, 0.0)
                .and_then(|t| t.format("%a"))
                .map(String::from)
                .unwrap_or_default();
            let letter = gtk::Label::new(Some(&l.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default()));
            letter.add_css_class("muted");
            letter.add_css_class("weekday");
            self.days.attach(&letter, d + 1, 0, 1, 1);
        }
        let (start, count) = shape(year, month);
        let start = (start - first_day).rem_euclid(7);
        if set.week_numbers {
            for row in 0..=(start + count - 1) / 7 {
                // A week is counted by its Thursday.
                let day = (row * 7 - start + 1 + (3 - first_day).rem_euclid(7)).clamp(1, count);
                let n = glib::DateTime::from_local(year, month, day, 12, 0, 0.0).map_or(0, |t| t.week_of_year());
                let l = gtk::Label::new(Some(&n.to_string()));
                l.add_css_class("muted");
                l.add_css_class("week");
                l.update_property(&[Property::Label(&format!("{} {n}", tr("Week")))]);
                self.days.attach(&l, 0, 1 + row, 1, 1);
            }
        }
        for d in 1..=count {
            let l = gtk::Label::builder().label(d.to_string()).halign(gtk::Align::Center).build();
            l.add_css_class("day");
            if away == 0 && d == now.day_of_month() {
                l.add_css_class("today");
                l.update_property(&[Property::Label(&format!("{d}, {}", tr("today")))]);
            }
            self.days.attach(&l, 1 + (start + d - 1) % 7, 1 + (start + d - 1) / 7, 1, 1);
        }
    }
}

/// The time there, and how far it is from here.
fn there(zone: &str, now: &glib::DateTime) -> Option<(String, String)> {
    // For a place that doesn't exist, GLib takes the time of Greenwich without a word.
    let z = glib::TimeZone::new(Some(zone));
    if z.identifier() != zone {
        return None;
    }
    let t = now.to_timezone(&z).ok()?;
    let (day, here) = (t.ymd(), now.ymd());
    let minutes = (t.utc_offset().as_minutes() - now.utc_offset().as_minutes()) as i32;
    let (h, m) = (minutes.abs() / 60, minutes.abs() % 60);
    let far = match (minutes, m) {
        (0, _) => tr("same time as here"),
        (_, 0) => format!("{}{h} {}", if minutes < 0 { "−" } else { "+" }, tr("h")),
        _ => format!("{}{h}:{m:02} {}", if minutes < 0 { "−" } else { "+" }, tr("h")),
    };
    let far = match day.cmp(&here) {
        std::cmp::Ordering::Less => format!("{}, {far}", tr("yesterday")),
        std::cmp::Ordering::Greater => format!("{}, {far}", tr("tomorrow")),
        std::cmp::Ordering::Equal => far,
    };
    let clock = shell().live.get::<iterum_components::Taskbar>().clock;
    // Twelve hours here are twelve hours there. Seconds would be too much for a list.
    let form = if clock.contains("%I") || clock.contains("%p") || clock.contains("%l") { "%I:%M %p" } else { "%H:%M" };
    Some((t.format(form).ok()?.to_string(), far))
}

fn other_places(list: &gtk::ListBox) {
    list.remove_all();
    let all = shell().live.get::<iterum_components::Clocks>().places;
    list.set_visible(!all.is_empty());
    let Ok(now) = glib::DateTime::now_local() else { return };
    for p in all {
        let (time, far) = there(&p.zone, &now).unwrap_or_else(|| ("–".into(), tr("there is no such place")));
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let name = gtk::Label::builder().label(p.title()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let gap = gtk::Label::builder().label(&far).xalign(0.0).hexpand(true).build();
        gap.add_css_class("muted");
        let t = gtk::Label::new(Some(&time));
        t.add_css_class("time");
        for w in [&name, &gap, &t] {
            line.append(w);
        }
        list.append(&gtk::ListBoxRow::builder().child(&line).activatable(false).focusable(false).build());
    }
}

fn place(w: &gtk::Window, c: Corner) {
    use gtk4_layer_shell::Edge;
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        w.set_anchor(e, false);
        w.set_margin(e, 12);
    }
    let edges: &[Edge] = match c {
        Corner::BottomRight => &[Edge::Bottom, Edge::Right],
        Corner::TopRight => &[Edge::Top, Edge::Right],
        Corner::BottomLeft => &[Edge::Bottom, Edge::Left],
        Corner::TopLeft => &[Edge::Top, Edge::Left],
        Corner::Top => &[Edge::Top],
    };
    for e in edges {
        w.set_anchor(*e, true);
    }
    let Some(around) = w.child().and_downcast::<gtk::Grid>() else { return };
    let Some(column) = around.child_at(1, 1) else { return };
    let framed = crate::style::frame_of(&shell().live);
    mark(&column, "sheet", framed.is_some());
    if let Some((frame, bar)) = framed {
        let side = if edges.contains(&Edge::Top) { Side::Top } else { Side::Bottom };
        panel::grow_from(&around, &column, side, frame.size as i32, bar);
        w.set_exclusive_zone(-1);
        w.set_margin(panel::edge(side), bar.filter(|(s, _)| *s == side).map_or(0, |(_, b)| b));
        for e in [Edge::Left, Edge::Right] {
            w.set_margin(e, 24 + bar.filter(|(s, _)| panel::edge(*s) == e).map_or(0, |(_, b)| b));
        }
    } else {
        panel::flat(&around, &column);
        w.set_exclusive_zone(0);
    }
}

/// The language dates are written in.
fn language() -> String {
    ["LC_ALL", "LC_TIME", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_begin_on_the_right_day() {
        assert_eq!(shape(2026, 12), (1, 31), "December 2026 begins on a Tuesday");
        assert_eq!(shape(2027, 2), (0, 28));
        assert_eq!(shape(2028, 2), (1, 29));
        assert_eq!(shape(2026, 3), (6, 31), "across the change to summer time too");
    }

    #[test]
    fn text_from_programs_is_made_safe() {
        for (given, want) in [
            ("plain", "plain"),
            ("<b>bold</b> & more", "&lt;b&gt;bold&lt;/b&gt; &amp; more"),
            ("<b>bold</b> &amp; more", "<b>bold</b> &amp; more"),
            ("<a href='http://x'>link</a>", "link"),
            ("<img src='x'/>picture", "picture"),
            ("<b>open", "&lt;b&gt;open"),
            ("1 < 2", "1 &lt; 2"),
            ("<span size='999999'>big</span>", "big"),
        ] {
            assert_eq!(safe_markup(given), want, "{given}");
        }
        assert!(safe_markup(&"x".repeat(1_000_000)).len() <= 2000);
    }

    #[test]
    fn quiet_time_can_pass_midnight() {
        let q = |h, m| in_quiet_time("22:00", "07:30", (h, m));
        assert!(q(23, 0) && q(0, 0) && q(7, 29) && q(22, 0));
        assert!(!q(7, 30) && !q(12, 0) && !q(21, 59));
        assert!(in_quiet_time("13:00", "14:00", (13, 30)) && !in_quiet_time("13:00", "14:00", (14, 0)));
        assert!(!in_quiet_time("", "", (3, 0)) && !in_quiet_time("25:99", "7:00", (3, 0)));
    }
}
