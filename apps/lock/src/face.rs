// SPDX-License-Identifier: GPL-3.0-or-later
//! What the lock screen looks like.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_components::{LockScreen, LockStyle, Wallpaper};
use iterum_ui::{Live, tr};

use crate::{Mode, check};

const CSS: &str = "
.lock { background: #15171C; color: #F4F6F9; }
.lock .clock { font-size: 92px; font-weight: 300; text-shadow: 0 2px 18px alpha(black, 0.5); font-feature-settings: 'tnum'; }
.lock .date { font-size: 20px; text-shadow: 0 1px 10px alpha(black, 0.6); }
.lock .name { font-size: 20px; font-weight: 600; text-shadow: 0 1px 10px alpha(black, 0.6); }
.lock entry.password { min-height: 42px; min-width: 290px; border-radius: 99px; padding: 0 16px; background: alpha(#0B0D11, 0.62); color: #F4F6F9; border: 1px solid alpha(white, 0.22); }
.lock .say { min-height: 22px; text-shadow: 0 1px 6px black; }
.lock .bad { color: #FFB4AB; }
.lock button { background: alpha(#0B0D11, 0.5); color: #F4F6F9; border: 1px solid alpha(white, 0.16); }
.lock button:hover { background: alpha(#0B0D11, 0.8); }
.lock.corners .clock { font-size: 104px; font-weight: 600; letter-spacing: -0.05em; }
.lock.top .clock { font-size: 128px; font-weight: 600; letter-spacing: -0.03em; }
.lock .face { min-width: 76px; min-height: 76px; border-radius: 99px; background: @it_accent; color: @it_on_accent; font-size: 30px; font-weight: 700; }
.lock .lockbar { background: @it_frame; color: @it_frame_text; padding: 34px 56px 48px; }
.lock .lockbar label { text-shadow: none; }
.lock .lockbar .clock { font-size: 300px; font-weight: 800; letter-spacing: -0.05em; line-height: 0.82; margin-left: -14px; }
.lock .lockbar .date { font-size: 25px; font-weight: 600; }
.lock .lockbar .face { border-radius: 12px; background: @it_frame_accent; color: @it_on_frame_accent; }
.lock .lockbar entry.password { border-radius: 9px; background: alpha(black, 0.24); border-color: transparent; color: inherit; }
.lock .lockbar button { background: alpha(@it_frame_text, 0.1); color: inherit; border-color: transparent; }
.lock .thinbar { background: @it_frame; min-width: 12px; }
.lock .shake { animation: shake 320ms ease-out; }
@keyframes shake { 20% { transform: translateX(-9px); } 40% { transform: translateX(8px); } 60% { transform: translateX(-5px); } 80% { transform: translateX(3px); } }
";

pub fn style() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2);
    }
}

pub struct Faces {
    mode: Mode,
    set: LockScreen,
    picture: Option<gdk::Texture>,
    people: Vec<(String, String)>,
    chosen: Cell<usize>,
    done: Rc<dyn Fn()>,
    busy: Cell<bool>,
    /// The password fields, one for each screen, with the line for messages below.
    fields: RefCell<Vec<(glib::WeakRef<gtk::PasswordEntry>, glib::WeakRef<gtk::Label>)>>,
    names: RefCell<Vec<glib::WeakRef<gtk::Label>>>,
    /// The first letter of the name, in a circle or square.
    faces: RefCell<Vec<glib::WeakRef<gtk::Label>>>,
}

fn last_file() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME").map_or_else(|| glib::home_dir().join(".local/state"), Into::into).join("iterum/last-user")
}

impl Faces {
    pub fn new(mode: Mode, live: &Live, done: Rc<dyn Fn()>) -> Rc<Self> {
        let set: LockScreen = live.get();
        let mut wall = live.get::<Wallpaper>();
        if !set.picture.is_empty() {
            wall.picture.clone_from(&set.picture);
        }
        let file = iterum_components::palette::file(&wall, iterum_ui::theme::look(live).dark);
        let people = match mode {
            Mode::Unlock => {
                let (user, full) = (glib::user_name().to_string_lossy().into_owned(), glib::real_name().to_string_lossy().into_owned());
                let full = if full.is_empty() || full == "Unknown" { user.clone() } else { full };
                vec![(user, full)]
            }
            Mode::Login => check::people(&std::fs::read_to_string("/etc/passwd").unwrap_or_default()),
        };
        let last = std::fs::read_to_string(last_file()).unwrap_or_default();
        let chosen = people.iter().position(|(n, _)| n == last.trim()).unwrap_or(0);
        Rc::new(Self {
            mode,
            set,
            picture: file.and_then(|f| gdk::Texture::from_filename(f).ok()),
            people,
            chosen: Cell::new(chosen),
            done,
            busy: Cell::new(false),
            fields: RefCell::default(),
            names: RefCell::default(),
            faces: RefCell::default(),
        })
    }

    pub fn window(self: &Rc<Self>, app: &gtk::Application) -> gtk::Window {
        let w = gtk::Window::builder().application(app).title(tr("Lock screen")).build();
        w.add_css_class("lock");
        let over = gtk::Overlay::new();
        if let Some(p) = &self.picture {
            over.set_child(Some(&gtk::Picture::builder().paintable(p).content_fit(gtk::ContentFit::Cover).can_shrink(true).build()));
        }
        let dim = gtk::Box::new(gtk::Orientation::Vertical, 0);
        // The bar has a ground of its own, so the picture can stay as it is.
        let bar = self.set.style == LockStyle::Bar;
        dim.set_opacity(if bar { 0.0 } else { self.set.dim });
        dim.add_css_class("lock");
        over.add_overlay(&dim);

        // Hours above minutes fill the bar.
        let format = if bar { self.set.clock.replace(':', "\n") } else { self.set.clock.clone() };
        let (clock, date) = (time(&format, "clock"), time(&self.set.date, "date"));
        let form = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Center).spacing(12).build();
        if self.set.style != LockStyle::Middle && (self.set.show_name || self.mode == Mode::Login) {
            let face = gtk::Label::builder().halign(if bar { gtk::Align::Start } else { gtk::Align::Center }).build();
            face.add_css_class("face");
            face.set_accessible_role(gtk::AccessibleRole::Presentation);
            self.faces.borrow_mut().push(face.downgrade());
            form.append(&face);
        }
        if self.set.show_name || self.mode == Mode::Login {
            let name = gtk::Label::new(None);
            name.add_css_class("name");
            name.set_xalign(if bar { 0.0 } else { 0.5 });
            self.names.borrow_mut().push(name.downgrade());
            form.append(&name);
        }
        let entry = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(tr("Password")).build();
        entry.update_property(&[Property::Label(&tr("Password"))]);
        let say = gtk::Label::builder().wrap(true).max_width_chars(44).justify(gtk::Justification::Center).build();
        say.add_css_class("say");
        say.set_accessible_role(gtk::AccessibleRole::Alert);
        form.append(&entry);
        form.append(&say);
        let more = self.corner(&entry);
        self.arrange(&w, &over, [clock.upcast_ref(), date.upcast_ref(), form.upcast_ref(), more.upcast_ref()]);
        self.fields.borrow_mut().push((entry.downgrade(), say.downgrade()));
        self.show_name();

        let me = Rc::downgrade(self);
        entry.connect_activate(move |e| {
            if let Some(m) = me.upgrade() {
                m.try_it(e.text().into());
            }
        });
        // Caps Lock is the usual reason for a wrong password.
        if let Some(k) = gdk::Display::default().and_then(|d| d.default_seat()).and_then(|s| s.keyboard()) {
            let say = say.downgrade();
            let update = move |k: &gdk::Device| {
                if let Some(s) = say.upgrade().filter(|s| !s.has_css_class("bad")) {
                    s.set_label(&if k.is_caps_locked() { tr("Caps Lock is on") } else { String::new() });
                }
            };
            update(&k);
            k.connect_caps_lock_state_notify(update);
        }
        // Typing works at once, wherever the focus is.
        w.set_child(Some(&over));
        gtk::prelude::GtkWindowExt::set_focus(&w, Some(&entry));
        let e = entry.clone();
        w.connect_is_active_notify(move |w| {
            if w.is_active() {
                e.grab_focus();
            }
        });
        w
    }

    /// Puts the parts where the design has them.
    fn arrange(&self, w: &gtk::Window, over: &gtk::Overlay, [clock, date, form, more]: [&gtk::Widget; 4]) {
        use gtk::Align::{Center, End, Start};
        let column = |gap: i32| gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(gap).build();
        let place = |b: &gtk::Box, x: gtk::Align, y: gtk::Align| {
            b.set_halign(x);
            b.set_valign(y);
            over.add_overlay(b);
        };
        let page = column(6);
        match self.set.style {
            LockStyle::Middle => {
                form.set_margin_top(54);
                [clock, date, form].into_iter().for_each(|x| page.append(x));
                place(&page, Center, Center);
            }
            LockStyle::Corners => {
                w.add_css_class("corners");
                for l in [clock, date] {
                    l.set_halign(Start);
                    page.append(l);
                }
                page.set_margin_start(70);
                page.set_margin_bottom(74);
                place(&page, Start, End);
                let right = column(0);
                right.append(form);
                right.set_margin_end(70);
                right.set_margin_bottom(84);
                place(&right, End, End);
            }
            LockStyle::TopAndBottom => {
                w.add_css_class("top");
                page.append(date);
                page.append(clock);
                page.set_margin_top(70);
                place(&page, Center, Start);
                let low = column(0);
                low.append(form);
                low.set_margin_bottom(56);
                place(&low, Center, End);
            }
            LockStyle::Bar => {
                let both = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                page.add_css_class("lockbar");
                page.set_width_request(560);
                page.set_spacing(18);
                clock.set_halign(Start);
                if let Some(l) = clock.downcast_ref::<gtk::Label>() {
                    l.set_xalign(0.0);
                }
                date.set_halign(Start);
                form.set_halign(gtk::Align::Fill);
                form.set_valign(End);
                form.set_vexpand(true);
                more.set_halign(Start);
                more.set_margin_end(0);
                more.set_margin_bottom(0);
                [clock, date, form, more].into_iter().for_each(|x| page.append(x));
                let thin = gtk::Box::new(gtk::Orientation::Vertical, 0);
                thin.add_css_class("thinbar");
                both.append(&page);
                both.append(&thin);
                place(&both, Start, gtk::Align::Fill);
                return;
            }
        }
        over.add_overlay(more);
    }

    fn show_name(&self) {
        let name = self.people.get(self.chosen.get()).map_or_else(String::new, |(_, f)| f.clone());
        self.names.borrow().iter().filter_map(glib::WeakRef::upgrade).for_each(|l| l.set_label(&name));
        let first: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        self.faces.borrow().iter().filter_map(glib::WeakRef::upgrade).for_each(|l| l.set_label(&first));
    }

    /// Other people, and sleep, restart, shut down.
    fn corner(self: &Rc<Self>, entry: &gtk::PasswordEntry) -> gtk::Widget {
        let row = gtk::Box::builder().spacing(10).halign(gtk::Align::End).valign(gtk::Align::End).margin_end(28).margin_bottom(28).build();
        if self.people.len() > 1 {
            let names: Vec<&str> = self.people.iter().map(|(_, f)| f.as_str()).collect();
            let list = gtk::DropDown::from_strings(&names);
            list.set_selected(self.chosen.get() as u32);
            iterum_ui::controls::name_list(&list, &tr("Who logs in"));
            let (me, e) = (Rc::downgrade(self), entry.clone());
            list.connect_selected_notify(move |l| {
                if let Some(m) = me.upgrade() {
                    m.chosen.set(l.selected() as usize);
                    m.show_name();
                    e.set_text("");
                    e.grab_focus();
                }
            });
            row.append(&list);
        }
        let mut buttons = vec![("weather-clear-night-symbolic", tr("Sleep"), "suspend")];
        // While someone is logged in, only they should end their programs.
        if self.mode == Mode::Login {
            buttons.push(("system-reboot-symbolic", tr("Restart"), "reboot"));
            buttons.push(("system-shutdown-symbolic", tr("Shut down"), "poweroff"));
        }
        for (icon, name, what) in buttons {
            let b = gtk::Button::builder().icon_name(icon).tooltip_text(&name).build();
            b.update_property(&[Property::Label(&name)]);
            b.connect_clicked(move |_| {
                let _ = Command::new("systemctl").arg(what).spawn();
            });
            row.append(&b);
        }
        row.upcast()
    }

    fn tell(&self, text: &str, bad: bool) {
        for (e, s) in self.fields.borrow().iter() {
            let (Some(e), Some(s)) = (e.upgrade(), s.upgrade()) else { continue };
            s.set_label(text);
            e.set_sensitive(!self.busy.get());
            if bad {
                s.add_css_class("bad");
                e.set_text("");
                e.add_css_class("shake");
                let e = e.clone();
                glib::timeout_add_local_once(Duration::from_millis(350), move || e.remove_css_class("shake"));
            } else {
                s.remove_css_class("bad");
            }
            if !self.busy.get() && e.root().and_downcast::<gtk::Window>().is_some_and(|w| w.is_active()) {
                e.grab_focus();
            }
        }
    }

    fn try_it(self: &Rc<Self>, password: String) {
        let Some((user, _)) = self.people.get(self.chosen.get()).cloned() else {
            return self.tell(&tr("Nobody can log in on this PC."), true);
        };
        if self.busy.replace(true) {
            return;
        }
        self.tell(&tr("Checking…"), false);
        let (me, mode) = (self.clone(), self.mode);
        glib::spawn_future_local(async move {
            let u = user.clone();
            let result = gio::spawn_blocking(move || match mode {
                Mode::Unlock => check::unlock(&u, password),
                Mode::Login => check::login(&u, password),
            });
            // If the check itself fails, the PC stays locked.
            let result = result.await.unwrap_or_else(|_| Err(tr("The password can't be checked.")));
            me.busy.set(false);
            match result {
                Ok(()) => {
                    if mode == Mode::Login {
                        let _ = std::fs::create_dir_all(last_file().parent().unwrap_or(&last_file()));
                        let _ = std::fs::write(last_file(), &user);
                    }
                    (me.done)();
                }
                Err(e) => me.tell(&e, true),
            }
        });
    }
}

fn time(format: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.add_css_class(class);
    l.set_visible(!format.is_empty());
    let (format, weak) = (format.to_string(), l.downgrade());
    let update = move || {
        let Some(l) = weak.upgrade() else { return glib::ControlFlow::Break };
        let now = glib::DateTime::now_local().and_then(|n| n.format(&format)).map(String::from).unwrap_or_default();
        if l.label() != now {
            l.set_label(&now);
        }
        glib::ControlFlow::Continue
    };
    update();
    glib::timeout_add_seconds_local(1, update);
    l
}
