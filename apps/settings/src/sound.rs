// SPDX-License-Identifier: GPL-3.0-or-later
//! Every speaker and microphone with all that can be set on it, and what each program uses.
//! Quick settings has the short version of this.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::Sound as Choices;
use iterum_schema::Value;
use iterum_system::sound::{self, Device, Sound, Stream, Way};
use iterum_ui::fold::beside;
use iterum_ui::{Live, tr};

/// Which slider belongs to what.
#[derive(Clone, PartialEq)]
enum Key {
    Volume(Way, String),
    Balance(String),
    Program(u32),
}

struct Page {
    live: Live,
    /// Holds the two below.
    all: gtk::Box,
    devices: gtk::Box,
    programs: gtk::Box,
    sliders: RefCell<Vec<(Key, gtk::Scale)>>,
    error: gtk::Label,
    shown: RefCell<Option<Sound>>,
    busy: Cell<bool>,
    /// Ends the listening when the page or the microphone changes.
    listening: RefCell<Option<Arc<AtomicBool>>>,
}

pub fn page(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    error.add_css_class("bad");
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&error);
    column.append(&all);
    let (devices, programs) = (gtk::Box::new(gtk::Orientation::Vertical, 12), gtk::Box::new(gtk::Orientation::Vertical, 12));
    all.append(&devices);
    all.append(&programs);
    let p = Rc::new(Page {
        live: live.clone(),
        all,
        devices,
        programs,
        sliders: RefCell::default(),
        error,
        shown: RefCell::default(),
        busy: Cell::default(),
        listening: RefCell::default(),
    });
    p.update();
    // Devices come and go, and other programs change volumes too.
    let weak = Rc::downgrade(&p);
    glib::timeout_add_local(Duration::from_millis(1200), move || {
        let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
        if p.all.is_mapped() {
            p.update();
        }
        glib::ControlFlow::Continue
    });
    let keep = RefCell::new(Some(p));
    column.connect_unrealize(move |_| {
        if let Some(p) = keep.take() {
            p.stop_listening();
        }
    });
    column.upcast()
}

fn title(t: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(t).xalign(0.0).margin_top(8).accessible_role(gtk::AccessibleRole::Heading).build();
    l.add_css_class("heading");
    l
}

fn card() -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    l.add_css_class("card");
    l
}

fn put(list: &gtk::ListBox, w: &impl IsA<gtk::Widget>) {
    list.append(&gtk::ListBoxRow::builder().child(w).activatable(false).focusable(false).build());
}

fn words(t: &str) -> gtk::Label {
    gtk::Label::builder().label(t).xalign(0.0).hexpand(true).wrap(true).build()
}

/// A slider with a name on its left.
fn slider(name: &str, full: &str, (from, to): (f64, f64), now: i32, f: impl Fn(i32) + 'static) -> (gtk::Box, gtk::Scale) {
    let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, from, to, 5.0);
    s.set_width_request(150);
    s.set_hexpand(true);
    s.set_value(f64::from(now));
    s.update_property(&[Property::Label(full)]);
    let wait: Rc<Cell<Option<i32>>> = Rc::default();
    let f = Rc::new(f);
    s.connect_change_value(move |_, _, v| {
        let (w, f) = (wait.clone(), f.clone());
        if w.replace(Some(v.clamp(from, to).round() as i32)).is_none() {
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
                if let Some(v) = w.take() {
                    f(v);
                }
            });
        }
        glib::Propagation::Proceed
    });
    let l = words(name);
    l.set_hexpand(false);
    l.set_width_chars(9);
    s.set_widget_name(full);
    (beside(&l, &s, 12, 90), s)
}

impl Page {
    fn work(self: &Rc<Self>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.work_and_keep(None, f);
    }

    fn work_and_keep(self: &Rc<Self>, keep: Option<(&'static str, Value)>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(f).await.unwrap_or(Ok(()));
            me.error.set_visible(r.is_err());
            me.error.set_label(r.as_ref().err().map_or("", String::as_str));
            if let (Ok(()), Some((key, v))) = (r, keep) {
                me.remember(key, v);
            }
            me.update();
        });
    }

    fn remember(&self, key: &str, v: Value) {
        if let Err(e) = self.live.set("sound", key, Some(v)) {
            self.error.set_label(&e.to_string());
            self.error.set_visible(true);
        }
    }

    fn update(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(Sound::read).await;
            me.busy.set(false);
            match now {
                // Not while something is being dragged.
                Ok(Ok(s)) if !me.dragging() => {
                    me.show(s);
                }
                Ok(Err(e)) => {
                    clear(&me.devices);
                    clear(&me.programs);
                    me.shown.take();
                    me.devices.append(&words(&e));
                }
                _ => {}
            }
        });
    }

    fn dragging(&self) -> bool {
        fn active(w: &gtk::Widget) -> bool {
            if w.is::<gtk::Scale>() && w.state_flags().contains(gtk::StateFlags::ACTIVE) {
                return true;
            }
            let mut c = w.first_child();
            while let Some(x) = c {
                if active(&x) {
                    return true;
                }
                c = x.next_sibling();
            }
            false
        }
        active(self.all.upcast_ref())
    }

    /// Shows what is new. What stayed the same isn't touched, so the keyboard stays where it is, and a click
    /// never meets a button that is just being replaced.
    fn show(self: &Rc<Self>, s: Sound) {
        // Without the numbers, which only move the sliders.
        let calm = |s: &Sound| {
            let devices: Vec<Device> = s.devices.iter().map(|d| Device { volume: 0, balance: 0, ..d.clone() }).collect();
            let mut streams = s.streams.clone();
            streams.iter_mut().for_each(|p| p.volume = 0);
            (devices, streams)
        };
        let new = calm(&s);
        let old = self.shown.borrow().as_ref().map(calm);
        let had = self.all.focus_child().and_then(|_| self.all.root()?.focus()).map(|w| w.widget_name());
        // Closures ask here what the device is like now.
        self.shown.replace(Some(s.clone()));
        let devices = old.as_ref().is_none_or(|o| o.0 != new.0);
        if devices {
            self.sliders.borrow_mut().retain(|(k, _)| matches!(k, Key::Program(_)));
            self.build_devices(&s);
        }
        if devices || old.is_none_or(|o| o.1 != new.1) {
            self.sliders.borrow_mut().retain(|(k, _)| !matches!(k, Key::Program(_)));
            self.build_programs(&s);
        }
        let lost = self.all.focus_child().is_none();
        if let Some(name) = had.filter(|n| lost && !n.is_empty())
            && let Some(w) = named(self.all.upcast_ref(), &name)
        {
            w.grab_focus();
        }
        for (key, scale) in self.sliders.borrow().iter() {
            let v = match key {
                Key::Volume(way, n) => s.of(*way).find(|d| d.name == *n).map(|d| d.volume as i32),
                Key::Balance(n) => s.of(Way::Output).find(|d| d.name == *n).map(|d| d.balance),
                Key::Program(id) => s.streams.iter().find(|p| p.id == *id).map(|p| p.volume as i32),
            };
            if let Some(v) = v.filter(|v| (scale.value() - f64::from(*v)).abs() >= 1.0) {
                scale.set_value(f64::from(v));
            }
        }
    }

    /// The device as it is now. What a button remembers may be old.
    fn now(&self, d: &Device) -> Device {
        let shown = self.shown.borrow();
        shown.iter().flat_map(|s| &s.devices).find(|x| x.way == d.way && x.name == d.name).unwrap_or(d).clone()
    }

    fn slider(&self, key: Key, name: &str, full: &str, range: (f64, f64), now: i32, f: impl Fn(i32) + 'static) -> gtk::Box {
        let (row, scale) = slider(name, full, range, now, f);
        self.sliders.borrow_mut().push((key, scale));
        row
    }

    fn build_devices(self: &Rc<Self>, s: &Sound) {
        let choices: Choices = self.live.get();
        clear(&self.devices);
        for (way, name) in [(Way::Output, tr("Speakers and headphones")), (Way::Input, tr("Microphones"))] {
            self.devices.append(&title(&name));
            let list = card();
            list.update_property(&[Property::Label(&name)]);
            // Nobody sees it. With it a single device is a round button too, and can't be switched off.
            let lead = gtk::CheckButton::new();
            let (hidden, shown): (Vec<&Device>, Vec<&Device>) = s.of(way).partition(|d| choices.hide.contains(&d.name) && !d.standard);
            for d in &shown {
                put(&list, &self.device(d, &lead));
            }
            if shown.is_empty() {
                put(&list, &words(&if way == Way::Output { tr("No speaker is connected") } else { tr("No microphone is connected") }));
            }
            if way == Way::Input && !shown.is_empty() {
                put(&list, &self.level(s));
                put(&list, &self.noise(s));
            }
            self.devices.append(&list);
            if !hidden.is_empty() {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                line.append(&words(&format!(
                    "{} {}",
                    tr("Hidden:"),
                    hidden.iter().map(|d| d.label.as_str()).collect::<Vec<_>>().join(", ")
                )));
                let b = gtk::Button::with_label(&tr("Show again"));
                b.set_valign(gtk::Align::Center);
                let (me, gone): (_, Vec<String>) = (Rc::downgrade(self), hidden.iter().map(|d| d.name.clone()).collect());
                b.connect_clicked(move |_| {
                    if let Some(m) = me.upgrade() {
                        let left = m.live.get::<Choices>().hide.into_iter().filter(|h| !gone.contains(h)).collect();
                        m.remember("hide", Value::List(left));
                        m.shown.take();
                        m.update();
                    }
                });
                line.append(&b);
                self.devices.append(&line);
            }
        }
        self.listen(s);
    }

    fn build_programs(self: &Rc<Self>, s: &Sound) {
        clear(&self.programs);
        self.programs.append(&title(&tr("Programs")));
        let list = card();
        list.update_property(&[Property::Label(&tr("Programs"))]);
        for p in &s.streams {
            put(&list, &self.program(p, s));
        }
        if s.streams.is_empty() {
            put(&list, &words(&tr("Programs appear here while they play or record.")));
        }
        self.programs.append(&list);
    }

    fn device(self: &Rc<Self>, d: &Device, lead: &gtk::CheckButton) -> gtk::Widget {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let choose = gtk::CheckButton::builder().child(&words(&d.label)).hexpand(true).active(d.standard).build();
        choose.set_widget_name(&format!("choose {}", d.name));
        choose.update_property(&[Property::Label(&d.label)]);
        choose.set_group(Some(lead));
        let keep = lead.clone();
        choose.connect_destroy(move |_| keep.set_group(gtk::CheckButton::NONE));
        let (me, d2) = (Rc::downgrade(self), d.clone());
        choose.connect_toggled(move |b| {
            if let Some(m) = me.upgrade().filter(|_| b.is_active()) {
                let d = d2.clone();
                m.work(move || d.choose());
            }
        });
        let tools = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        if d.way == Way::Output {
            let b = iterum_ui::controls::named_button(&tr("Test"), &format!("{}: {}", tr("Play a test sound"), d.label));
            b.set_widget_name(&format!("test {}", d.name));
            let (me, d2) = (Rc::downgrade(self), d.clone());
            b.connect_clicked(move |_| {
                if let Some(m) = me.upgrade() {
                    let d = d2.clone();
                    m.work(move || d.test());
                }
            });
            tools.append(&b);
        }
        let mute = gtk::ToggleButton::builder()
            .icon_name(match (d.way, d.muted) {
                (Way::Output, true) => "audio-volume-muted-symbolic",
                (Way::Output, false) => "audio-volume-high-symbolic",
                (Way::Input, true) => "microphone-sensitivity-muted-symbolic",
                (Way::Input, false) => "microphone-sensitivity-high-symbolic",
            })
            .active(d.muted)
            .tooltip_text(tr("Mute"))
            .build();
        mute.set_widget_name(&format!("mute {}", d.name));
        mute.update_property(&[Property::Label(&format!("{}: {}", tr("Mute"), d.label))]);
        let (me, d2) = (Rc::downgrade(self), d.clone());
        mute.connect_toggled(move |b| {
            if let Some(m) = me.upgrade() {
                let (d, on) = (d2.clone(), b.is_active());
                m.work(move || d.mute(Some(on)));
            }
        });
        tools.append(&mute);
        if !d.standard {
            let b = iterum_ui::controls::icon_button("view-conceal-symbolic", &format!("{}: {}", tr("Hide"), d.label));
            let (me, name) = (Rc::downgrade(self), d.name.clone());
            b.connect_clicked(move |_| {
                if let Some(m) = me.upgrade() {
                    let mut all = m.live.get::<Choices>().hide;
                    all.push(name.clone());
                    m.remember("hide", Value::List(all));
                    m.shown.take();
                    m.update();
                }
            });
            tools.append(&b);
        }
        column.append(&beside(&choose, &tools, 12, 170));
        let (me, d2) = (Rc::downgrade(self), d.clone());
        let key = Key::Volume(d.way, d.name.clone());
        column.append(&self.slider(
            key,
            &tr("Volume"),
            &format!("{} {}", tr("Volume"), d.label),
            (0.0, 100.0),
            d.volume as i32,
            move |v| {
                if let Some(m) = me.upgrade() {
                    let d = m.now(&d2);
                    m.work(move || d.set_volume(v as u32));
                }
            },
        ));
        if d.standard && d.way == Way::Output {
            let (me, d2) = (Rc::downgrade(self), d.clone());
            let key = Key::Balance(d.name.clone());
            column.append(&self.slider(
                key,
                &tr("Balance"),
                &format!("{} {}", tr("Balance"), d.label),
                (-100.0, 100.0),
                d.balance,
                move |v| {
                    if let Some(m) = me.upgrade() {
                        let d = m.now(&d2);
                        m.work(move || d.set_balance(v));
                    }
                },
            ));
        }
        if d.ports.len() > 1 {
            let names: Vec<String> = d
                .ports
                .iter()
                .map(|p| if p.plugged { p.label.clone() } else { format!("{} ({})", p.label, tr("not plugged in")) })
                .collect();
            let list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
            list.set_selected(d.ports.iter().position(|p| p.name == d.port).unwrap_or(0) as u32);
            iterum_ui::controls::name_list(&list, &format!("{}: {}", tr("Connection"), d.label));
            let (me, d2) = (Rc::downgrade(self), d.clone());
            list.connect_selected_notify(move |l| {
                if let (Some(m), Some(p)) = (me.upgrade(), d2.ports.get(l.selected() as usize)) {
                    let (d, p) = (d2.clone(), p.name.clone());
                    m.work(move || d.set_port(&p));
                }
            });
            column.append(&beside(&words(&tr("Connection")), &list, 12, 90));
        }
        column.upcast()
    }

    /// A bar that moves when the chosen microphone hears something.
    fn level(self: &Rc<Self>, s: &Sound) -> gtk::Widget {
        let bar =
            gtk::LevelBar::builder().min_value(0.0).max_value(1.0).width_request(150).hexpand(true).valign(gtk::Align::Center).build();
        bar.set_widget_name("level");
        let name = s.of(Way::Input).find(|d| d.standard).map_or(String::new(), |d| d.label.clone());
        bar.update_property(&[Property::Label(&format!("{}: {name}", tr("Level")))]);
        beside(&words(&tr("Say something. The bar moves when this microphone hears you.")), &bar, 12, 170).upcast()
    }

    fn noise(self: &Rc<Self>, s: &Sound) -> gtk::Widget {
        let on = s.of(Way::Input).any(sound::is_clean);
        let b = gtk::Switch::builder().active(on).valign(gtk::Align::Center).halign(gtk::Align::End).build();
        b.set_widget_name("noise");
        b.update_property(&[Property::Label(&tr("Remove noise"))]);
        let now = s.of(Way::Input).find(|d| d.standard && !sound::is_clean(d)).or(s.of(Way::Input).find(|d| !sound::is_clean(d))).cloned();
        let me = Rc::downgrade(self);
        b.connect_active_notify(move |b| {
            let Some(m) = me.upgrade() else { return };
            let on = b.is_active();
            let d = now.clone();
            // First done and then written down, else the desktop would start the same at the same time.
            m.work_and_keep(Some(("noise-removal", Value::Bool(on))), move || sound::clean(d.as_ref().filter(|_| on)));
        });
        beside(&words(&tr("Remove noise such as fans and hum from the microphone")), &b, 12, 170).upcast()
    }

    fn program(self: &Rc<Self>, p: &Stream, s: &Sound) -> gtk::Widget {
        let to: Vec<Device> = s.of(p.way).cloned().collect();
        let names: Vec<String> = std::iter::once(tr("Standard device")).chain(to.iter().map(|d| d.label.clone())).collect();
        let list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        iterum_ui::controls::name_list(&list, &format!("{}: {}", tr("Device"), p.program));
        list.set_selected(if p.own_device { to.iter().position(|d| d.name == p.device).map_or(0, |i| i + 1) } else { 0 } as u32);
        let (me, p2) = (Rc::downgrade(self), p.clone());
        list.connect_selected_notify(move |l| {
            let Some(m) = me.upgrade() else { return };
            let (p, d) = (p2.clone(), (l.selected() as usize).checked_sub(1).and_then(|i| to.get(i).cloned()));
            m.work(move || p.send(d.as_ref()));
        });
        let name = gtk::Label::builder().label(&p.program).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        column.append(&beside(&name, &list, 12, 130));
        let (me, p2) = (Rc::downgrade(self), p.clone());
        column.append(&self.slider(
            Key::Program(p.id),
            &tr("Volume"),
            &format!("{} {}", tr("Volume"), p.program),
            (0.0, 100.0),
            p.volume as i32,
            move |v| {
                if let Some(m) = me.upgrade() {
                    let p = p2.clone();
                    m.work(move || p.set_volume(v as u32));
                }
            },
        ));
        column.upcast()
    }

    fn stop_listening(&self) {
        if let Some(l) = self.listening.take() {
            l.store(false, Ordering::Relaxed);
        }
    }

    fn listen(self: &Rc<Self>, s: &Sound) {
        self.stop_listening();
        let Some(name) = s.of(Way::Input).find(|d| d.standard).map(|d| d.name.clone()) else { return };
        let Some(bar) = named(self.all.upcast_ref(), "level").and_downcast::<gtk::LevelBar>() else { return };
        let on = Arc::new(AtomicBool::new(true));
        self.listening.replace(Some(on.clone()));
        let heard = Arc::new(std::sync::Mutex::new(0.0f64));
        let (h, o) = (heard.clone(), on.clone());
        std::thread::spawn(move || {
            let _ = sound::listen(&name, |v| {
                if let Ok(mut h) = h.lock() {
                    *h = h.max(v);
                }
                o.load(Ordering::Relaxed)
            });
        });
        let bar = bar.downgrade();
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(b) = bar.upgrade().filter(|_| on.load(Ordering::Relaxed)) else {
                // The bar is gone, so nobody looks any more.
                on.store(false, Ordering::Relaxed);
                return glib::ControlFlow::Break;
            };
            let new = heard.lock().map(|mut h| std::mem::take(&mut *h)).unwrap_or(0.0);
            // Falls slowly, so short sounds can be seen.
            b.set_value(new.max(b.value() - 0.08).max(0.0));
            glib::ControlFlow::Continue
        });
    }
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn named(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if w.widget_name() == name {
        return Some(w.clone());
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(hit) = named(&x, name) {
            return Some(hit);
        }
        c = x.next_sibling();
    }
    None
}
