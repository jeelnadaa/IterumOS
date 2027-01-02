// SPDX-License-Identifier: GPL-3.0-or-later
//! What the lock screen looks like.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_components::{LockScreen, LockStyle, Wallpaper};
use iterum_system::turn::{self, Turn};
use iterum_ui::{Live, tr};

use crate::{Mode, check};

const CSS: &str = "
.lock { background: #15171C; color: white; }
.lock .clock { font-size: 92px; font-weight: 300; font-feature-settings: 'tnum'; }
.lock .clock, .lock .date, .lock .name, .lock .say { text-shadow: 0 1px 14px alpha(black, 0.28); }
.lock .date { font-size: 21px; font-weight: 500; }
.lock .name { font-size: 14px; font-weight: 700; }
.lock .pass { background: alpha(white, 0.15); border-radius: 23px; padding: 0 6px 0 14px; min-height: 46px; box-shadow: 0 0 0 2px transparent; transition: box-shadow 160ms; }
.lock .pass:focus-within { box-shadow: 0 0 0 2px @it_accent; }
.lock .pass entry { min-height: 40px; background: none; border: none; box-shadow: none; outline: none; color: inherit; font-size: 14px; padding: 0 4px; }
.lock .keys { background: alpha(#15181C, 0.82); border-radius: 18px; padding: 10px; }
.lock .keys .key { padding: 0; min-width: 0; min-height: 0; font-size: 17px; background: alpha(white, 0.1); color: white; border-radius: 8px; }
.lock .keys .key:hover { background: alpha(white, 0.2); }
.lock .keys .key.other { font-size: 14px; }
.lock .keys .key.held { background: @it_accent; color: @it_on_accent; }
.lock .pass placeholder { color: alpha(white, 0.71); }
.lock .pass .go { min-width: 34px; min-height: 34px; padding: 0; border-radius: 99px; background: alpha(white, 0.2); border: none; }
.lock .pass .go:hover { background: alpha(white, 0.32); }
.lock .say { min-height: 20px; font-size: 13px; }
.lock .bad { color: #FFC9C2; }
.lock .quiet { background: alpha(#0B0D11, 0.3); color: white; border: none; border-radius: 99px; min-width: 36px; min-height: 36px; padding: 0; }
.lock .quiet:hover { background: alpha(#0B0D11, 0.6); }
.lock dropdown > button { background: alpha(#0B0D11, 0.3); color: white; border: none; border-radius: 99px; }
.lock.corners .clock { font-size: 104px; font-weight: 600; letter-spacing: -0.05em; margin-bottom: -10px; }
.lock.top .clock { font-family: 'Hanken Grotesk'; font-size: 128px; font-weight: 600; letter-spacing: -0.03em; margin-top: -14px; }
.lock .face { min-width: 76px; min-height: 76px; border-radius: 99px; background: @it_accent; color: @it_on_accent; font-size: 30px; font-weight: 700; box-shadow: 0 14px 34px alpha(black, 0.4); }
.lock .lockbar { background: @it_frame; color: @it_frame_text; padding: 34px 60px 24px 56px; }
.lock .lockbar .date, .lock .lockbar .name, .lock .lockbar .say { text-shadow: none; }
.lock .lockbar .clock { font-size: 200px; font-weight: 800; letter-spacing: -0.05em; }
.lock .lockbar .date { font-size: 26px; font-weight: 600; }
.lock .lockbar .name { font-size: 20px; }
.lock .lockbar .face { min-width: 82px; min-height: 82px; border-radius: 12px; background: @it_frame_accent; color: @it_on_frame_accent; box-shadow: none; }
.lock .lockbar .pass { border-radius: 9px; background: alpha(black, 0.24); }
.lock .lockbar .pass:focus-within { box-shadow: 0 0 0 2px @it_frame_accent; }
.lock .lockbar .pass .go { border-radius: 7px; background: @it_frame_accent; color: @it_on_frame_accent; }
.lock .thinbar { background: @it_frame; min-width: 12px; }
.lock .shake { animation: shake 400ms ease-out; }
@keyframes shake { 20% { transform: translateX(-12px); } 45% { transform: translateX(10px); } 70% { transform: translateX(-6px); } }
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
    dark: bool,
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
        let dark = iterum_ui::theme::look(live).dark;
        let file = iterum_components::palette::file(&wall, dark);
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
            dark,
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
        // White letters need a darker ground on the light pictures.
        dim.set_opacity(if bar {
            0.0
        } else if self.dark {
            self.set.dim
        } else {
            self.set.dim.max(0.38)
        });
        dim.add_css_class("lock");
        over.add_overlay(&dim);

        let date = time(&self.set.date, "date");
        // Hours above minutes fill the bar.
        let clock: gtk::Widget = if bar && now(&self.set.clock).chars().filter(char::is_ascii_digit).count() == 4 {
            digits(&self.set.clock).upcast()
        } else {
            time(&if bar { self.set.clock.replace(':', "\n") } else { self.set.clock.clone() }, "clock").upcast()
        };
        let named = self.set.show_name || self.mode == Mode::Login;
        let form = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Center).spacing(12).build();
        let face = gtk::Label::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build();
        face.add_css_class("face");
        face.set_accessible_role(gtk::AccessibleRole::Presentation);
        self.faces.borrow_mut().push(face.downgrade());
        let name = gtk::Label::builder().xalign(if bar { 0.0 } else { 0.5 }).build();
        name.add_css_class("name");
        self.names.borrow_mut().push(name.downgrade());
        let entry = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(tr("Password")).build();
        entry.update_property(&[Property::Label(&tr("Password"))]);
        let say = gtk::Label::builder().wrap(true).max_width_chars(44).justify(gtk::Justification::Center).build();
        say.add_css_class("say");
        say.set_accessible_role(gtk::AccessibleRole::Alert);
        entry.set_hexpand(true);
        let pass = gtk::Box::builder().spacing(4).width_request(280).build();
        pass.add_css_class("pass");
        pass.append(&gtk::Image::builder().icon_name("changes-prevent-symbolic").pixel_size(16).build());
        pass.append(&entry);
        let go = gtk::Button::builder().icon_name("go-next-symbolic").valign(gtk::Align::Center).tooltip_text(tr("Unlock")).build();
        go.add_css_class("go");
        go.update_property(&[Property::Label(&tr("Unlock"))]);
        let e = entry.clone();
        go.connect_clicked(move |_| e.emit_activate());
        pass.append(&go);
        if bar {
            // The letter stands beside the name and the password.
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
            let column =
                gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).hexpand(true).valign(gtk::Align::End).build();
            if named {
                line.append(&face);
                column.append(&name);
            }
            column.append(&pass);
            line.append(&column);
            form.append(&line);
        } else {
            if named {
                form.append(&face);
                form.append(&name);
            }
            form.append(&pass);
        }
        form.append(&say);
        let more = self.corner(&entry);
        self.arrange(&w, &over, [&clock, date.upcast_ref(), form.upcast_ref(), more.upcast_ref()]);
        self.fields.borrow_mut().push((entry.downgrade(), say.downgrade()));
        self.show_name();
        self.watch_usb(&w);

        let me = Rc::downgrade(self);
        entry.connect_activate(move |e| {
            if let Some(m) = me.upgrade() {
                m.try_it(e.text().into(), false);
            }
        });
        // With Shift the desktop starts without the user's settings.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let (me, field) = (Rc::downgrade(self), entry.downgrade());
        keys.connect_key_pressed(move |_, k, _, with| {
            let enter = matches!(k, gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter);
            if let (true, true, Some(m), Some(e)) = (enter, with.contains(gdk::ModifierType::SHIFT_MASK), me.upgrade(), field.upgrade()) {
                m.try_it(e.text().into(), true);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        entry.add_controller(keys);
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
                page.set_spacing(0);
                place(&page, Start, End);
                let right = column(0);
                right.append(form);
                right.set_margin_end(70);
                // The line for messages below takes its room from here.
                right.set_margin_bottom(42);
                place(&right, End, End);
            }
            LockStyle::TopAndBottom => {
                w.add_css_class("top");
                page.append(date);
                page.append(clock);
                page.set_margin_top(78);
                page.set_spacing(0);
                place(&page, Center, Start);
                let low = column(0);
                low.append(form);
                low.set_margin_bottom(24);
                place(&low, Center, End);
            }
            LockStyle::Bar => {
                let both = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                page.add_css_class("lockbar");
                page.set_width_request(560);
                page.set_spacing(0);
                date.set_margin_top(44);
                clock.set_halign(Start);
                if let Some(l) = clock.downcast_ref::<gtk::Label>() {
                    l.set_xalign(0.0);
                }
                date.set_halign(Start);
                form.set_halign(gtk::Align::Fill);
                form.set_valign(End);
                form.set_vexpand(true);
                [clock, date, form].into_iter().for_each(|x| page.append(x));
                let thin = gtk::Box::new(gtk::Orientation::Vertical, 0);
                thin.add_css_class("thinbar");
                both.append(&page);
                both.append(&thin);
                place(&both, Start, gtk::Align::Fill);
            }
        }
        over.add_overlay(more);
    }

    /// Says when something was plugged in that isn't used before somebody unlocks. `iter usb` keeps the list.
    fn watch_usb(self: &Rc<Self>, w: &gtk::Window) {
        if self.mode == Mode::Login {
            return;
        }
        let root = std::env::var_os("ITERUM_ROOT").map_or_else(|| "/".into(), std::path::PathBuf::from);
        let folder = gio::File::for_path(root.join("run/iterum/usb-waiting"));
        let Ok(m) = folder.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) else { return };
        let me = Rc::downgrade(self);
        m.connect_changed(move |_, _, _, what| {
            if let (Some(me), gio::FileMonitorEvent::Created) = (me.upgrade(), what) {
                me.tell(&tr("Something was plugged in. It waits until you unlock."), false);
            }
        });
        // As long as this window is there.
        w.connect_destroy(move |_| {
            m.cancel();
        });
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
        row.append(&self.keys_button(entry));
        let mut buttons = vec![("weather-clear-night-symbolic", tr("Sleep"), "sleep")];
        // While someone is logged in, only they should end their programs.
        if self.mode == Mode::Login {
            buttons.push(("system-reboot-symbolic", tr("Restart"), "restart"));
            buttons.push(("system-shutdown-symbolic", tr("Shut down"), "off"));
        }
        for (icon, name, what) in buttons {
            let b = gtk::Button::builder().icon_name(icon).tooltip_text(&name).build();
            b.add_css_class("quiet");
            b.update_property(&[Property::Label(&name)]);
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                let me = me.clone();
                glib::spawn_future_local(async move {
                    let no = gio::spawn_blocking(move || Turn::parse(what).map(|t| turn::now(t, false))).await;
                    if let (Ok(Some(Err(why))), Some(me)) = (no, me.upgrade()) {
                        me.tell(&format!("{} {why}", tr("Not now.")), true);
                    }
                });
            });
            row.append(&b);
        }
        row.upcast()
    }

    /// Who can't use a real keyboard has to get in, too.
    fn keys_button(self: &Rc<Self>, entry: &gtk::PasswordEntry) -> gtk::Widget {
        let b = gtk::ToggleButton::builder().icon_name("input-keyboard-symbolic").tooltip_text(tr("Keyboard on the screen")).build();
        b.add_css_class("quiet");
        b.update_property(&[Property::Label(&tr("Keyboard on the screen"))]);
        let field = entry.downgrade();
        let shown: RefCell<Option<Rc<iterum_ui::touch_keys::TouchKeys>>> = RefCell::new(None);
        b.connect_toggled(move |b| {
            if let Some(old) = shown.take() {
                if let Some(p) = old.widget.parent().and_downcast::<gtk::Overlay>() {
                    p.remove_overlay(&old.widget);
                }
                return;
            }
            let Some(over) = b.ancestor(gtk::Overlay::static_type()).and_downcast::<gtk::Overlay>() else { return };
            let weak = b.downgrade();
            let close = move || {
                if let Some(b) = weak.upgrade() {
                    b.set_active(false);
                }
            };
            let to = field.clone();
            // Written right into the field: the compositor takes no keys from programs while the PC is locked.
            let press = move |keys: Vec<u32>, text: Option<String>| {
                use iterum_ui::touch_keys::{BACKSPACE, ENTER};
                let Some(e) = to.upgrade() else { return };
                let mut at = e.position();
                match (keys.last(), text) {
                    (_, Some(t)) => {
                        e.insert_text(&t, &mut at);
                        e.set_position(at);
                    }
                    (Some(&BACKSPACE), _) if at > 0 => e.delete_text(at - 1, at),
                    (Some(&ENTER), _) => e.emit_activate(),
                    _ => {}
                }
            };
            let keys = iterum_ui::touch_keys::TouchKeys::new(over.width(), press, close);
            let k = &keys.widget;
            k.set_halign(gtk::Align::Center);
            // Where the password isn't.
            let low = field.upgrade().and_then(|e| e.compute_bounds(&over)).is_some_and(|b| b.y() > over.height() as f32 / 2.0);
            k.set_valign(if low { gtk::Align::Start } else { gtk::Align::End });
            k.set_margin_top(60);
            k.set_margin_bottom(84);
            over.add_overlay(k);
            if let Some(e) = field.upgrade() {
                e.grab_focus();
            }
            shown.replace(Some(keys));
        });
        b.upcast()
    }

    fn tell(&self, text: &str, bad: bool) {
        for (e, s) in self.fields.borrow().iter() {
            let (Some(e), Some(s)) = (e.upgrade(), s.upgrade()) else { continue };
            s.set_label(text);
            e.set_sensitive(!self.busy.get());
            if bad {
                s.add_css_class("bad");
                e.set_text("");
                // The whole field shakes its head.
                let field = e.parent().unwrap_or_else(|| e.clone().upcast());
                field.add_css_class("shake");
                glib::timeout_add_local_once(Duration::from_millis(420), move || field.remove_css_class("shake"));
            } else {
                s.remove_css_class("bad");
            }
            if !self.busy.get() && e.root().and_downcast::<gtk::Window>().is_some_and(|w| w.is_active()) {
                e.grab_focus();
            }
        }
    }

    fn try_it(self: &Rc<Self>, password: String, safe: bool) {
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
                Mode::Login => check::login(&u, password, safe),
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

fn now(format: &str) -> String {
    glib::DateTime::now_local().and_then(|n| n.format(format)).map(String::from).unwrap_or_default()
}

/// Two large digits above two, each in a place of the same width, so nothing moves when they change.
fn digits(format: &str) -> gtk::DrawingArea {
    const WIDE: f64 = 200.0;
    const HIGH: f64 = 264.0;
    // On a low screen everything still has to fit.
    let height =
        gdk::Display::default().and_then(|d| d.monitors().item(0)).and_downcast::<gdk::Monitor>().map_or(900, |m| m.geometry().height());
    let k = (f64::from(height - 330) / (2.0 * HIGH)).clamp(0.3, 1.0);
    let area = gtk::DrawingArea::builder().content_width((2.0 * WIDE * k) as i32).content_height((2.0 * HIGH * k) as i32).build();
    area.set_accessible_role(gtk::AccessibleRole::Img);
    let shown = Rc::new(RefCell::new(String::new()));
    let text = shown.clone();
    area.set_draw_func(move |a, cx, _, _| {
        let c = a.color();
        cx.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into());
        let layout = a.create_pango_layout(None);
        let mut font = a.pango_context().font_description().unwrap_or_default();
        font.set_absolute_size(322.0 * k * f64::from(gtk::pango::SCALE));
        font.set_weight(gtk::pango::Weight::Ultrabold);
        layout.set_font_description(Some(&font));
        for (i, d) in text.borrow().chars().filter(char::is_ascii_digit).take(4).enumerate() {
            layout.set_text(&d.to_string());
            let (_, logical) = layout.pixel_extents();
            let (x, y) = ((i % 2) as f64 * WIDE * k, (i / 2) as f64 * HIGH * k);
            // On the line where letters of this size stand in a row of 264.
            let base = f64::from(layout.baseline()) / f64::from(gtk::pango::SCALE);
            cx.move_to(x + (WIDE * k - f64::from(logical.width())) / 2.0, y + 244.0 * k - base);
            pangocairo::functions::show_layout(cx, &layout);
        }
    });
    let (format, weak) = (format.to_string(), area.downgrade());
    let update = move || {
        let Some(a) = weak.upgrade() else { return glib::ControlFlow::Break };
        let t = now(&format);
        if *shown.borrow() != t {
            a.update_property(&[Property::Label(&t)]);
            shown.replace(t);
            a.queue_draw();
        }
        glib::ControlFlow::Continue
    };
    update();
    glib::timeout_add_seconds_local(1, update);
    area
}

fn time(format: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.add_css_class(class);
    l.set_visible(!format.is_empty());
    let (format, weak) = (format.to_string(), l.downgrade());
    let update = move || {
        let Some(l) = weak.upgrade() else { return glib::ControlFlow::Break };
        let text = now(&format);
        if l.label() != text {
            l.set_label(&text);
        }
        glib::ControlFlow::Continue
    };
    update();
    glib::timeout_add_seconds_local(1, update);
    l
}
