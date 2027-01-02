// SPDX-License-Identifier: GPL-3.0-or-later
//! The sound page of quick settings: which speaker, which microphone, and what each program uses.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::Sound as Choices;
use iterum_schema::Value;
use iterum_system::sound::{self, Device, Sound, Stream, Way};
use iterum_ui::tr;

use crate::panel::{clear, heading};
use crate::shell;

pub fn icon(d: &Device) -> &'static str {
    let is = |words: &[&str]| {
        let port = d.ports.iter().find(|p| p.name == d.port).map_or("", |p| p.label.as_str());
        let all = format!("{} {} {port}", d.label, d.name).to_lowercase();
        words.iter().any(|w| all.contains(w))
    };
    match d.way {
        Way::Input if is(&["headset", "head"]) => "audio-headset-symbolic",
        Way::Input if is(&["camera", "webcam"]) => "camera-web-symbolic",
        Way::Input => "audio-input-microphone-symbolic",
        Way::Output if is(&["headphone", "headset", "earbud", "buds"]) => "audio-headphones-symbolic",
        Way::Output if is(&["hdmi", "displayport", "tv", "monitor"]) => "video-display-symbolic",
        Way::Output if d.bus == "bluetooth" => "bluetooth-active-symbolic",
        Way::Output => "audio-speakers-symbolic",
    }
}

/// Keeps noise removal and joined outputs as the settings say, from login on.
#[derive(Default)]
struct Keeper {
    /// Something is missing for it, such as a headset that isn't there yet.
    missing: Cell<bool>,
    busy: Cell<bool>,
    /// The settings changed while it was busy.
    again: Cell<bool>,
}

impl Keeper {
    fn apply(self: &Rc<Self>, choose: bool) {
        if self.busy.replace(true) {
            self.again.set(self.again.get() || choose);
            return;
        }
        let me = self.clone();
        let c: Choices = shell().live.get();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || sound::restore(c.noise_removal, &c.together, choose)).await;
            // Without a sound system it is tried again with its first device.
            me.missing.set(!matches!(r, Ok(Ok(true))));
            me.busy.set(false);
            if me.again.take() {
                me.apply(true);
            }
        });
    }
}

pub fn follow_settings() {
    let keeper = Rc::new(Keeper { missing: Cell::new(true), ..Keeper::default() });
    let k = keeper.clone();
    shell().status.follow_sound_changes(move || {
        if k.missing.get() {
            k.apply(false);
        }
        true
    });
    std::mem::forget(shell().live.on_change(move |changed| {
        if changed.contains(&"sound") {
            keeper.apply(true);
        }
    }));
}

fn remember(key: &str, v: Value) -> Result<(), String> {
    shell().live.set("sound", key, Some(v)).map_err(|e| e.to_string())
}

/// What makes the page look different. Volumes only move sliders.
type Look = (Vec<(String, String, bool)>, Vec<(u32, String, String, bool)>, bool);

struct Page {
    list: gtk::Box,
    /// Says what went wrong.
    error: gtk::Label,
    shown: RefCell<Look>,
    /// Sliders and what they belong to.
    sliders: RefCell<Vec<(Key, gtk::Scale)>>,
    several: Cell<bool>,
    busy: Cell<bool>,
    /// Something changed while it was still reading, so what it reads may be old.
    again: Cell<bool>,
}

#[derive(Clone, PartialEq)]
enum Key {
    Device(Way, String),
    Stream(u32),
}

/// Builds the page. It follows every change while it is on screen.
pub fn page(back: impl Fn() + 'static) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b = iterum_ui::controls::icon_button("go-previous-symbolic", &tr("Back"));
    b.connect_clicked(move |_| back());
    head.append(&b);
    head.append(&heading(&tr("Sound")));
    column.append(&head);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    column.append(
        &gtk::ScrolledWindow::builder()
            .child(&list)
            .max_content_height(520)
            .propagate_natural_height(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build(),
    );
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
    error.add_css_class("bad");
    column.append(&error);
    let page = Rc::new(Page {
        list,
        error,
        shown: RefCell::default(),
        sliders: RefCell::default(),
        several: Cell::new(shell().live.get::<Choices>().together.len() > 1),
        busy: Cell::default(),
        again: Cell::default(),
    });
    page.update();
    let (weak, here) = (Rc::downgrade(&page), column.downgrade());
    // The page lives as long as its widget.
    let keep = RefCell::new(Some(page));
    column.connect_destroy(move |_| drop(keep.take()));
    shell().status.follow_sound_changes(move || {
        let (Some(p), Some(_)) = (weak.upgrade(), here.upgrade()) else { return false };
        p.update();
        true
    });
    column.upcast()
}

impl Page {
    /// Runs one change away from the window, so a slow sound system never stops it.
    fn work(&self, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.work_and_keep(None, f);
    }

    /// The same, and once it is done it stays like this for the next login.
    fn work_and_keep(&self, keep: Option<(&'static str, Value)>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let error = self.error.clone();
        glib::spawn_future_local(async move {
            let mut r = gio::spawn_blocking(f).await.unwrap_or(Ok(()));
            if let (Ok(()), Some((key, v))) = (&r, keep) {
                r = remember(key, v);
            }
            error.set_visible(r.is_err());
            error.set_label(&r.err().unwrap_or_default());
            shell().status.sound_changed();
        });
    }

    fn update(self: &Rc<Self>) {
        if self.busy.replace(true) {
            self.again.set(true);
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(Sound::read).await;
            me.busy.set(false);
            if me.again.take() {
                me.update();
                return;
            }
            match now {
                Ok(Ok(s)) => me.show(s),
                Ok(Err(e)) => {
                    clear(&me.list);
                    me.shown.take();
                    me.list.append(&gtk::Label::builder().label(tr(&e)).wrap(true).xalign(0.0).build());
                }
                Err(_) => {}
            }
        });
    }

    fn show(self: &Rc<Self>, mut s: Sound) {
        // Hidden in Settings. One that is used is shown all the same.
        let choices: Choices = shell().live.get();
        s.devices.retain(|d| d.standard || !choices.hide.contains(&d.name));
        // The joined output stands for those it plays on, and they have a tick each.
        if self.several.get() && s.of(Way::Output).any(|d| d.standard && sound::is_together(d)) {
            s.devices.retain(|d| !sound::is_together(d));
            for d in s.devices.iter_mut().filter(|d| d.way == Way::Output) {
                d.standard = choices.together.contains(&d.name);
            }
        }
        let look: Look = (
            s.devices.iter().map(|d| (d.name.clone(), d.label.clone(), d.standard)).collect(),
            s.streams.iter().map(|p| (p.id, p.program.clone(), p.device.clone(), p.own_device)).collect(),
            self.several.get(),
        );
        if *self.shown.borrow() != look {
            self.shown.replace(look);
            self.build(&s);
        }
        for (key, scale) in self.sliders.borrow().iter() {
            let v = match key {
                Key::Device(way, name) => s.of(*way).find(|d| d.name == *name).map(|d| d.volume),
                Key::Stream(id) => s.streams.iter().find(|p| p.id == *id).map(|p| p.volume),
            };
            if let Some(v) = v
                && (scale.value() - f64::from(v)).abs() > 1.0
                && !scale.state_flags().contains(gtk::StateFlags::ACTIVE)
            {
                scale.set_value(f64::from(v));
            }
        }
    }

    fn build(self: &Rc<Self>, s: &Sound) {
        // The keyboard stays where it was, though the rows are new.
        let had = self.list.focus_child().and_then(|_| self.list.root()?.focus()).map(|w| w.widget_name());
        clear(&self.list);
        self.sliders.borrow_mut().clear();
        for (way, title) in [(Way::Output, tr("Play on")), (Way::Input, tr("Record from"))] {
            self.list.append(&small_title(&title));
            // Nobody sees it. With it a single device is a round button too, and can't be switched off.
            let first = gtk::CheckButton::new();
            for d in s.of(way) {
                self.list.append(&self.device(d, s, &first));
            }
            if s.of(way).next().is_none() {
                self.list.append(&muted(&if way == Way::Output {
                    tr("No speaker is connected")
                } else {
                    tr("No microphone is connected")
                }));
            }
            if way == Way::Output && s.of(way).count() > 1 {
                let b = gtk::CheckButton::builder().label(tr("Play on several at once")).active(self.several.get()).build();
                b.set_widget_name("several");
                let me = Rc::downgrade(self);
                b.connect_toggled(move |b| {
                    let Some(me) = me.upgrade() else { return };
                    me.several.set(b.is_active());
                    if b.is_active() {
                        me.update();
                    } else {
                        me.work_and_keep(Some(("together", Value::List(vec![]))), || sound::together(&[]));
                    }
                });
                self.list.append(&b);
            }
        }
        if !s.streams.is_empty() {
            self.list.append(&small_title(&tr("Programs")));
            for p in &s.streams {
                self.list.append(&self.program(p, s));
            }
        }
        if let Some(name) = had {
            let mut w = self.list.first_child();
            while let Some(c) = w {
                if let Some(hit) = find(&c, &name) {
                    hit.grab_focus();
                    break;
                }
                w = c.next_sibling();
            }
        }
    }

    fn device(self: &Rc<Self>, d: &Device, s: &Sound, first: &gtk::CheckButton) -> gtk::Widget {
        let several = self.several.get() && d.way == Way::Output;
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        line.append(&gtk::Image::from_icon_name(icon(d)));
        line.append(&gtk::Label::builder().label(&d.label).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
        let choose = gtk::CheckButton::builder().child(&line).hexpand(true).build();
        choose.set_widget_name(&d.name);
        choose.set_tooltip_text(Some(&d.label));
        choose.update_property(&[Property::Label(&d.label)]);
        // Without a group it looks and works like a box to tick, for several at once.
        if !several {
            choose.set_group(Some(first));
            let keep = first.clone();
            choose.connect_destroy(move |_| keep.set_group(gtk::CheckButton::NONE));
        }
        choose.set_active(d.standard);
        let (me, d2, all) = (Rc::downgrade(self), d.clone(), s.clone());
        choose.connect_toggled(move |b| {
            let Some(me) = me.upgrade() else { return };
            if several {
                let on = me.ticked();
                let wanted: Vec<Device> = all.of(Way::Output).filter(|d| on.contains(&d.name)).cloned().collect();
                let names = if wanted.len() > 1 { wanted.iter().map(|d| d.name.clone()).collect() } else { vec![] };
                me.work_and_keep(Some(("together", Value::List(names))), move || match wanted.as_slice() {
                    [] => Ok(()),
                    [one] => sound::together(&[]).and_then(|()| one.choose()),
                    many => sound::together(&many.iter().collect::<Vec<_>>()),
                });
            } else if b.is_active() {
                let d = d2.clone();
                me.work(move || d.choose());
            }
        });
        let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        row.append(&choose);
        if d.standard || several {
            let d2 = d.clone();
            row.append(&self.slider(
                Key::Device(d.way, d.name.clone()),
                &format!("{} {}", tr("Volume"), d.label),
                d.volume,
                move |me, v| {
                    let d = d2.clone();
                    me.work(move || d.set_volume(v));
                },
            ));
        }
        row.upcast()
    }

    /// Names of the outputs that are ticked now.
    fn ticked(&self) -> Vec<String> {
        let outputs: Vec<String> = self.shown.borrow().0.iter().map(|d| d.0.clone()).collect();
        let mut on = vec![];
        let mut w = self.list.first_child();
        while let Some(c) = w {
            if let Some(b) = c.first_child().and_downcast::<gtk::CheckButton>()
                && b.is_active()
                && outputs.contains(&b.widget_name().to_string())
            {
                on.push(b.widget_name().to_string());
            }
            w = c.next_sibling();
        }
        on
    }

    fn program(self: &Rc<Self>, p: &Stream, s: &Sound) -> gtk::Widget {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let app = shell().apps.id_of(&p.program);
        line.append(&gtk::Image::builder().gicon(&shell().apps.icon(&app)).pixel_size(20).build());
        line.append(
            &gtk::Label::builder()
                .label(&p.program)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .tooltip_text(&p.what)
                .build(),
        );
        let to: Vec<Device> = s.of(p.way).cloned().collect();
        let names: Vec<String> = std::iter::once(tr("Standard device")).chain(to.iter().map(|d| d.label.clone())).collect();
        let list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        list.set_widget_name(&format!("device of {}", p.id));
        iterum_ui::controls::name_list(&list, &format!("{}: {}", tr("Device"), p.program));
        let now = if p.own_device { to.iter().position(|d| d.name == p.device).map_or(0, |i| i + 1) } else { 0 };
        list.set_selected(now as u32);
        let (p2, me) = (p.clone(), Rc::downgrade(self));
        list.connect_selected_notify(move |l| {
            let Some(me) = me.upgrade() else { return };
            let (p, d) = (p2.clone(), (l.selected() as usize).checked_sub(1).and_then(|i| to.get(i).cloned()));
            me.work(move || p.send(d.as_ref()));
        });
        line.append(&list);
        let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        row.append(&line);
        let p2 = p.clone();
        row.append(&self.slider(Key::Stream(p.id), &format!("{} {}", tr("Volume"), p.program), p.volume, move |me, v| {
            let p = p2.clone();
            me.work(move || p.set_volume(v));
        }));
        row.upcast()
    }

    fn slider(self: &Rc<Self>, key: Key, name: &str, now: u32, f: impl Fn(&Self, u32) + 'static) -> gtk::Scale {
        let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 5.0);
        s.set_value(f64::from(now));
        s.set_widget_name(name);
        s.update_property(&[Property::Label(name)]);
        // Only what a person does, not what `show` sets.
        let wait: Rc<Cell<Option<u32>>> = Rc::default();
        let (f, me) = (Rc::new(f), Rc::downgrade(self));
        s.connect_change_value(move |_, _, v| {
            let (wait, f, me) = (wait.clone(), f.clone(), me.clone());
            // While it is dragged there are many values. One each 40 ms is enough.
            if wait.replace(Some(v.clamp(0.0, 100.0).round() as u32)).is_none() {
                glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
                    if let (Some(v), Some(me)) = (wait.take(), me.upgrade()) {
                        f(&me, v);
                    }
                });
            }
            glib::Propagation::Proceed
        });
        self.sliders.borrow_mut().push((key, s.clone()));
        s
    }
}

fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if w.widget_name() == name {
        return Some(w.clone());
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(hit) = find(&x, name) {
            return Some(hit);
        }
        c = x.next_sibling();
    }
    None
}

fn small_title(t: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(t).xalign(0.0).margin_top(6).accessible_role(gtk::AccessibleRole::Heading).build();
    l.add_css_class("muted");
    l
}

fn muted(t: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(t).xalign(0.0).build();
    l.add_css_class("muted");
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_get_a_fitting_picture() {
        let d = |way, label: &str, bus: &str| {
            icon(&Device {
                name: String::new(),
                label: label.into(),
                way,
                standard: false,
                volume: 0,
                balance: 0,
                muted: false,
                ports: vec![],
                port: String::new(),
                bus: bus.into(),
                ..Device::default()
            })
        };
        assert_eq!(d(Way::Output, "Built-in Audio", "pci"), "audio-speakers-symbolic");
        assert_eq!(d(Way::Output, "WH-1000 Headphones", "bluetooth"), "audio-headphones-symbolic");
        assert_eq!(d(Way::Output, "Boom Box", "bluetooth"), "bluetooth-active-symbolic");
        assert_eq!(d(Way::Output, "HDMI 2", "pci"), "video-display-symbolic");
        assert_eq!(d(Way::Input, "USB Webcam", "usb"), "camera-web-symbolic");
        assert_eq!(d(Way::Input, "Built-in Audio", "pci"), "audio-input-microphone-symbolic");
    }
}
