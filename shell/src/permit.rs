// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks for the administrator's password when a program needs more rights (SPEC section 8).
//!
//! polkit decides which steps need it and checks the password itself. This is only the window: it
//! says which program wants what, passes the password on, and forgets it. While it is open it has the
//! whole keyboard, so no other program can read along or answer.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk::accessible::{Property, Relation};
use gtk::{gio, glib, prelude::*};
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};
use iterum_system::admin::{self, Attempt, News};
use iterum_ui::tr;

use crate::panel::{Menu, Place};

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY: &str = "/org/freedesktop/PolicyKit1/Authority";
const OURS: &str = "/org/iterum/PolicyKit1/AuthenticationAgent";
const INTERFACE: &str = r#"<node><interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
<method name="BeginAuthentication"><arg type="s"/><arg type="s"/><arg type="s"/><arg type="a{ss}"/><arg type="s"/><arg type="a(sa{sv})"/></method>
<method name="CancelAuthentication"><arg type="s"/></method>
</interface></node>"#;

struct Request {
    message: String,
    icon: String,
    details: HashMap<String, String>,
    cookie: String,
    /// Who may say yes, the user first.
    people: Vec<String>,
    call: gio::DBusMethodInvocation,
}

pub struct Permits {
    app: gtk::Application,
    waiting: RefCell<VecDeque<Request>>,
    open: RefCell<Option<Rc<Asking>>>,
}

/// The window for one request.
struct Asking {
    request: Request,
    menu: Rc<Menu>,
    attempt: RefCell<Option<Attempt>>,
    /// Counts the attempts, so that late news of an earlier one is dropped.
    round: Cell<u32>,
    person: RefCell<String>,
    entry: gtk::PasswordEntry,
    says: gtk::Label,
    ok: gtk::Button,
    /// The question is there, and the answer may be sent.
    asked: Cell<bool>,
    /// What was typed before the question came.
    typed: Cell<bool>,
    left: Cell<u32>,
}

/// As often as a login lets someone try.
const TRIES: u32 = 3;

impl Permits {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        Rc::new(Self { app: app.clone(), waiting: RefCell::default(), open: RefCell::default() })
    }

    pub fn start(self: &Rc<Self>) {
        let me = self.clone();
        gio::bus_get(gio::BusType::System, gio::Cancellable::NONE, move |bus| {
            // Without it nothing on this PC can ask either.
            let Ok(bus) = bus else { return };
            let node = gio::DBusNodeInfo::for_xml(INTERFACE).expect("our own text is right");
            let info = node.lookup_interface("org.freedesktop.PolicyKit1.AuthenticationAgent").expect("it is in there");
            let m = me.clone();
            let b = bus.clone();
            let made = bus
                .register_object(OURS, &info)
                .method_call(move |_, sender, _, _, method, args, call| m.call(&b, sender, method, &args, call))
                .build();
            if let Err(e) = made {
                eprintln!("Programs can't ask for the administrator's password: {e}");
                return;
            }
            // Each time polkit starts, it has to hear of us again.
            gio::bus_watch_name_on_connection(
                &bus,
                POLKIT,
                gio::BusNameWatcherFlags::AUTO_START,
                |bus, _, _| register(&bus),
                move |_, _| me.forget_all(),
            );
        });
    }

    fn call(
        self: &Rc<Self>,
        bus: &gio::DBusConnection,
        sender: Option<&str>,
        method: &str,
        args: &glib::Variant,
        call: gio::DBusMethodInvocation,
    ) {
        let (me, method, args, sender) = (self.clone(), method.to_string(), args.clone(), sender.map(str::to_string));
        // Anyone on the PC could send this. Only polkit may, or a program could make up a question.
        let who = (POLKIT,).to_variant();
        bus.call(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&who),
            None,
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
            move |owner| {
                let owner = owner.ok().and_then(|o| o.child_value(0).get::<String>());
                if owner.is_none() || owner != sender {
                    call.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "Only polkit may ask.");
                    return;
                }
                match method.as_str() {
                    "BeginAuthentication" => me.begin(&args, call),
                    "CancelAuthentication" => {
                        me.cancel(&args.child_value(0).get::<String>().unwrap_or_default());
                        call.return_value(None);
                    }
                    _ => call.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", "This isn't known here."),
                }
            },
        );
    }

    fn begin(self: &Rc<Self>, args: &glib::Variant, call: gio::DBusMethodInvocation) {
        let text = |i: usize| args.child_value(i).get::<String>().unwrap_or_default();
        let me = std::env::var("USER").unwrap_or_else(|_| glib::user_name().to_string_lossy().into_owned());
        let mut people: Vec<String> = args
            .child_value(5)
            .iter()
            .filter(|i| i.child_value(0).get::<String>().is_some_and(|k| k == "unix-user"))
            .filter_map(|i| glib::VariantDict::new(Some(&i.child_value(1))).lookup::<u32>("uid").ok().flatten())
            .filter_map(admin::user_name)
            .collect();
        people.sort_by_key(|p| *p != me);
        if people.is_empty() {
            failed(call, "Nobody on this PC may allow it.");
            return;
        }
        let details = args.child_value(3).get().unwrap_or_default();
        self.waiting.borrow_mut().push_back(Request { message: text(1), icon: text(2), details, cookie: text(4), people, call });
        self.next();
    }

    fn cancel(self: &Rc<Self>, cookie: &str) {
        let gone = {
            let mut w = self.waiting.borrow_mut();
            let at = w.iter().position(|r| r.cookie == cookie);
            at.and_then(|i| w.remove(i))
        };
        if let Some(r) = gone {
            failed(r.call, "It isn't needed any more.");
        }
        let open = self.open.borrow().clone().filter(|a| a.request.cookie == cookie);
        if let Some(a) = open {
            self.end(&a, false);
        }
    }

    fn forget_all(self: &Rc<Self>) {
        self.waiting.borrow_mut().clear();
        let open = self.open.borrow().clone();
        if let Some(a) = open {
            self.end(&a, false);
        }
    }

    /// One window at a time. The others wait.
    fn next(self: &Rc<Self>) {
        if self.open.borrow().is_some() {
            return;
        }
        let Some(r) = self.waiting.borrow_mut().pop_front() else { return };
        let a = self.window(r);
        *self.open.borrow_mut() = Some(a.clone());
        a.menu.open();
        a.entry.grab_focus();
        self.attempt(&a);
    }

    fn end(self: &Rc<Self>, a: &Rc<Asking>, allowed: bool) {
        // Also taken back when the window goes, so it isn't in the memory longer than needed.
        a.entry.set_text("");
        a.round.set(a.round.get() + 1);
        a.attempt.take();
        let was_open = self.open.borrow().as_ref().is_some_and(|o| Rc::ptr_eq(o, a));
        if !was_open {
            return;
        }
        self.open.take();
        a.menu.close();
        let window = a.menu.window.clone();
        glib::timeout_add_local_once(Duration::from_millis(400), move || window.destroy());
        if allowed {
            a.request.call.clone().return_value(None);
        } else {
            failed(a.request.call.clone(), "The user said no.");
        }
        self.next();
    }

    fn window(self: &Rc<Self>, request: Request) -> Rc<Asking> {
        let sheet = gtk::Box::new(gtk::Orientation::Vertical, 14);
        sheet.add_css_class("sheet");
        sheet.set_size_request(420, -1);

        let head = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let known = gtk::gdk::Display::default().is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(&request.icon));
        let icon = if known { request.icon.as_str() } else { "dialog-password-symbolic" };
        head.append(&gtk::Image::builder().icon_name(icon).pixel_size(40).valign(gtk::Align::Start).build());
        let words = gtk::Box::new(gtk::Orientation::Vertical, 4);
        words.set_hexpand(true);
        let title = gtk::Label::builder().label(tr("Allow this?")).xalign(0.0).build();
        title.add_css_class("question");
        words.append(&title);
        let message = gtk::Label::builder().label(&request.message).xalign(0.0).wrap(true).max_width_chars(44).build();
        words.append(&message);
        head.append(&words);
        sheet.append(&head);
        // Which command exactly. The message alone could be the same for a harmless and a bad one.
        if let Some(line) = request.details.get("command_line").or_else(|| request.details.get("program")) {
            let l =
                gtk::Label::builder().label(line).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).selectable(true).build();
            l.set_lines(4);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.set_can_focus(false);
            l.add_css_class("monospace");
            l.add_css_class("muted");
            l.add_css_class("small");
            sheet.append(&l);
        }

        let person = request.people[0].clone();
        let choice = (request.people.len() > 1).then(|| {
            let names: Vec<&str> = request.people.iter().map(String::as_str).collect();
            let d = gtk::DropDown::from_strings(&names);
            iterum_ui::controls::name_list(&d, &tr("Administrator"));
            sheet.append(&d);
            d
        });
        let entry = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(tr("Password")).build();
        entry.update_property(&[Property::Label(&tr("Password"))]);
        sheet.append(&entry);
        let says = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).max_width_chars(48).build();
        says.set_accessible_role(gtk::AccessibleRole::Alert);
        sheet.append(&says);

        let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        let no = gtk::Button::with_label(&tr("Cancel"));
        let ok = gtk::Button::with_label(&tr("Allow"));
        ok.add_css_class("suggested-action");
        buttons.append(&no);
        buttons.append(&ok);
        sheet.append(&buttons);

        let menu = Menu::new(&self.app, "permission", Place::Middle, &sheet);
        menu.sticky.set(true);
        menu.window.set_layer(Layer::Overlay);
        menu.window.set_keyboard_mode(KeyboardMode::Exclusive);
        menu.window.update_property(&[Property::Label(&tr("Allow this?"))]);
        menu.window.update_relation(&[Relation::DescribedBy(&[message.upcast_ref()])]);

        let a = Rc::new(Asking {
            request,
            menu,
            attempt: RefCell::default(),
            round: Cell::new(0),
            person: RefCell::new(person),
            entry,
            says,
            ok,
            asked: Cell::new(false),
            typed: Cell::new(false),
            left: Cell::new(TRIES),
        });

        let (me, w) = (self.clone(), Rc::downgrade(&a));
        let send = Rc::new(move || {
            if let Some(a) = w.upgrade() {
                me.send(&a);
            }
        });
        let s = send.clone();
        a.entry.connect_activate(move |_| s());
        a.ok.connect_clicked(move |_| send());
        let (me, w) = (self.clone(), Rc::downgrade(&a));
        let refuse = Rc::new(move || {
            if let Some(a) = w.upgrade() {
                me.end(&a, false);
            }
        });
        let r = refuse.clone();
        no.connect_clicked(move |_| r());
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                refuse();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        a.menu.window.add_controller(keys);
        if let Some(d) = choice {
            let (me, w) = (self.clone(), Rc::downgrade(&a));
            d.connect_selected_notify(move |d| {
                if let Some(a) = w.upgrade()
                    && let Some(p) = a.request.people.get(d.selected() as usize)
                {
                    a.person.replace(p.clone());
                    me.attempt(&a);
                }
            });
        }
        a
    }

    /// Begins at once, not only with the password: the other side may also take a finger.
    fn attempt(self: &Rc<Self>, a: &Rc<Asking>) {
        let round = a.round.get() + 1;
        a.round.set(round);
        a.attempt.take();
        a.asked.set(false);
        a.typed.set(false);
        a.ok.set_sensitive(true);
        a.entry.set_sensitive(true);
        let (tell, told) = std::sync::mpsc::channel();
        let told = Arc::new(Mutex::new(told));
        let made = admin::begin(&a.person.borrow(), &a.request.cookie, move |n| drop(tell.send(n)));
        match made {
            Ok(t) => {
                a.attempt.replace(Some(t));
            }
            Err(e) => {
                a.say(&tr(&e), true);
                a.ok.set_sensitive(false);
                return;
            }
        }
        let (me, w) = (self.clone(), Rc::downgrade(a));
        glib::spawn_future_local(async move {
            loop {
                // Ends with the attempt, which drops the other side.
                let t = told.clone();
                let Ok(Some(n)) = gio::spawn_blocking(move || t.lock().ok()?.recv().ok()).await else { return };
                let Some(a) = w.upgrade().filter(|a| a.round.get() == round) else { return };
                me.heard(&a, n);
            }
        });
    }

    fn heard(self: &Rc<Self>, a: &Rc<Asking>, news: News) {
        match news {
            News::Question { .. } => {
                a.asked.set(true);
                if a.typed.take() {
                    self.send(a);
                }
            }
            News::Note(t) => a.say(&t, false),
            News::Problem(t) => a.say(&t, true),
            News::Done(true) => self.end(a, true),
            News::Done(false) => {
                a.left.set(a.left.get() - 1);
                if a.left.get() == 0 {
                    self.end(a, false);
                    return;
                }
                a.say(&tr("That password isn't right."), true);
                self.attempt(a);
                a.entry.grab_focus();
            }
        }
    }

    fn send(&self, a: &Rc<Asking>) {
        if a.entry.text().is_empty() || !a.ok.is_sensitive() {
            return;
        }
        if !a.asked.replace(false) {
            // The question is a moment late.
            a.typed.set(true);
            return;
        }
        if let Some(t) = a.attempt.borrow().as_ref() {
            t.answer(&a.entry.text());
        }
        a.entry.set_text("");
        a.says.set_visible(false);
        a.ok.set_sensitive(false);
        a.entry.set_sensitive(false);
    }
}

impl Asking {
    fn say(&self, text: &str, bad: bool) {
        self.says.set_label(text);
        self.says.set_visible(!text.is_empty());
        if bad { self.says.add_css_class("bad") } else { self.says.remove_css_class("bad") }
    }
}

fn failed(call: gio::DBusMethodInvocation, why: &str) {
    call.return_dbus_error("org.freedesktop.PolicyKit1.Error.Cancelled", why);
}

/// Tells polkit that questions for this login come to us.
fn register(bus: &gio::DBusConnection) {
    let bus = bus.clone();
    glib::spawn_future_local(async move {
        let session = match std::env::var("XDG_SESSION_ID") {
            Ok(s) if !s.is_empty() => s,
            _ => match session_of_this(&bus).await {
                Some(s) => s,
                None => return,
            },
        };
        let mut about = HashMap::new();
        about.insert("session-id", session.to_variant());
        let words = std::env::var("LANG").unwrap_or_else(|_| "C".into());
        let args = (("unix-session", about), words, OURS).to_variant();
        let r = bus
            .call_future(
                Some(POLKIT),
                AUTHORITY,
                "org.freedesktop.PolicyKit1.Authority",
                "RegisterAuthenticationAgent",
                Some(&args),
                None,
                gio::DBusCallFlags::NONE,
                10_000,
            )
            .await;
        if let Err(e) = r {
            eprintln!("Programs can't ask for the administrator's password here: {e}");
        }
    });
}

async fn session_of_this(bus: &gio::DBusConnection) -> Option<String> {
    let l = "org.freedesktop.login1";
    let args = (std::process::id(),).to_variant();
    let path = bus
        .call_future(
            Some(l),
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetSessionByPID",
            Some(&args),
            None,
            gio::DBusCallFlags::NONE,
            5000,
        )
        .await
        .ok()?
        .child_value(0)
        .str()?
        .to_string();
    let args = ("org.freedesktop.login1.Session", "Id").to_variant();
    let v = bus
        .call_future(Some(l), &path, "org.freedesktop.DBus.Properties", "Get", Some(&args), None, gio::DBusCallFlags::NONE, 5000)
        .await
        .ok()?;
    v.child_value(0).as_variant()?.get()
}
