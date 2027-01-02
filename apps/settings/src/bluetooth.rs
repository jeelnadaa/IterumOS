// SPDX-License-Identifier: GPL-3.0-or-later
//! Bluetooth: what is paired, what is near, and the questions while something is paired.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_bluetooth::{Answer, Bluetooth, Device, Question, State};
use iterum_ui::controls::{fact, icon_button};
use iterum_ui::tr;

use crate::look::card;

struct Page {
    all: gtk::Box,
    error: gtk::Label,
    bluetooth: RefCell<Option<Bluetooth>>,
    shown: RefCell<Option<State>>,
    /// The device that is being paired or connected, by its address.
    busy: RefCell<Option<String>>,
    /// Another look is already planned.
    soon: Cell<bool>,
    watching: RefCell<Vec<gio::SignalSubscription>>,
    question: RefCell<Option<gtk::Window>>,
}

pub fn page() -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    error.add_css_class("bad");
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&error);
    column.append(&all);
    let p = Rc::new(Page {
        all,
        error,
        bluetooth: RefCell::default(),
        shown: RefCell::default(),
        busy: RefCell::default(),
        soon: Cell::default(),
        watching: RefCell::default(),
        question: RefCell::default(),
    });
    let me = p.clone();
    glib::spawn_future_local(async move { me.begin().await });
    let keep = RefCell::new(Some(p));
    // Looking for devices costs battery, here and there. It ends with the page. When the whole window
    // closes, BlueZ ends it, because the one who asked is gone.
    column.connect_unrealize(move |_| {
        if let Some(p) = keep.take() {
            p.watching.borrow_mut().clear();
            if let Some(w) = p.question.take() {
                w.destroy();
            }
            if let Some(b) = p.bluetooth.take() {
                glib::spawn_future_local(async move {
                    let _ = b.find(false).await;
                });
            }
        }
    });
    column.upcast()
}

fn title(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).margin_top(8).accessible_role(gtk::AccessibleRole::Heading).build();
    l.add_css_class("heading");
    l
}

fn icon(d: &Device) -> &'static str {
    match d.icon.as_str() {
        "input-keyboard" => "input-keyboard-symbolic",
        "input-mouse" | "input-tablet" => "input-mouse-symbolic",
        "input-gaming" => "input-gaming-symbolic",
        "phone" => "phone-symbolic",
        "computer" => "computer-symbolic",
        i if i.starts_with("audio") => "audio-headphones-symbolic",
        _ => "bluetooth-active-symbolic",
    }
}

impl Page {
    async fn begin(self: Rc<Self>) {
        let b = match Bluetooth::connect().await {
            Ok(b) => b,
            Err(e) => return self.say(&e),
        };
        self.bluetooth.replace(Some(b.clone()));
        let weak = Rc::downgrade(&self);
        self.watching.replace(b.watch(move || {
            if let Some(p) = weak.upgrade() {
                p.look_soon();
            }
        }));
        let weak = Rc::downgrade(&self);
        let _ = b
            .answer_with(move |name, q, a| {
                if let Some(p) = weak.upgrade() {
                    p.ask(&name, q, a);
                }
            })
            .await;
        self.look().await;
        if self.shown.borrow().as_ref().and_then(|s| s.radio.as_ref()).is_some_and(|r| r.on) {
            let _ = b.find(true).await;
        }
    }

    fn say(&self, text: &str) {
        self.error.set_label(&tr(text));
        self.error.set_visible(!text.is_empty());
    }

    /// While something is looked for, news come many times a second.
    fn look_soon(self: &Rc<Self>) {
        if self.soon.replace(true) {
            return;
        }
        let me = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
            me.soon.set(false);
            glib::spawn_future_local(async move { me.look().await });
        });
    }

    async fn look(self: &Rc<Self>) {
        let Some(b) = self.bluetooth.borrow().clone() else { return };
        let new = match b.read().await {
            Ok(mut s) => {
                // Only for the order. Else the list would be made anew all the time.
                for d in &mut s.devices {
                    d.signal = None;
                }
                s
            }
            Err(_) => State::default(),
        };
        // A list that is being used isn't taken away because of a radio wave.
        let same = self.shown.borrow().as_ref() == Some(&new);
        if !same {
            self.shown.replace(Some(new));
            self.draw();
        }
    }

    /// Does something, then shows what became of it.
    fn act<F: Future<Output = Result<(), String>> + 'static>(self: &Rc<Self>, f: impl FnOnce(Bluetooth) -> F) {
        let Some(b) = self.bluetooth.borrow().clone() else { return };
        self.say("");
        let (me, work) = (self.clone(), f(b));
        glib::spawn_future_local(async move {
            let r = work.await;
            me.busy.replace(None);
            if let Some(w) = me.question.take() {
                w.destroy();
            }
            if let Err(e) = r {
                me.say(&e);
            }
            me.shown.replace(None);
            me.look().await;
        });
    }

    fn draw(self: &Rc<Self>) {
        while let Some(c) = self.all.first_child() {
            self.all.remove(&c);
        }
        let state = self.shown.borrow().clone().unwrap_or_default();
        let Some(radio) = state.radio else {
            self.all.append(&card([fact(&tr("Bluetooth"), &tr("This PC has none, or its service isn't running"), &gtk::Label::new(None))]));
            return;
        };
        let switch = |name: &str, on: bool| {
            let s = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
            s.update_property(&[Property::Label(name)]);
            s
        };
        let on = switch(&tr("Bluetooth"), radio.on);
        let me = self.clone();
        on.connect_active_notify(move |s| {
            let on = s.is_active();
            me.act(move |b| async move {
                b.switch(on).await?;
                if on {
                    let _ = b.find(true).await;
                }
                Ok(())
            });
        });
        let mut rows = vec![fact(&tr("Bluetooth"), &format!("{} {}", tr("This PC is called"), radio.name), &on)];
        if radio.on {
            let seen = switch(&tr("Let others find this PC"), radio.visible);
            let me = self.clone();
            seen.connect_active_notify(move |s| {
                let on = s.is_active();
                me.act(move |b| async move { b.show_this(on).await });
            });
            rows.push(fact(&tr("Let others find this PC"), &tr("For three minutes, to pair from a phone"), &seen));
        }
        self.all.append(&card(rows));
        if !radio.on {
            return;
        }
        let (mine, near): (Vec<Device>, Vec<Device>) = state.devices.into_iter().partition(|d| d.paired);
        if !mine.is_empty() {
            self.all.append(&title(&tr("Your devices")));
            self.all.append(&card(mine.iter().map(|d| self.mine(d))));
        }
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        head.append(&title(&tr("New devices")));
        head.append(&gtk::Spinner::builder().spinning(radio.finding).visible(radio.finding).valign(gtk::Align::End).build());
        self.all.append(&head);
        let near: Vec<_> = near.iter().filter(|d| d.named).map(|d| self.new_one(d)).collect();
        if near.is_empty() {
            let l = gtk::Label::builder()
                .label(tr("Switch the device on and make it ready for pairing. Often a button has to be held."))
                .xalign(0.0)
                .wrap(true)
                .build();
            l.add_css_class("muted");
            self.all.append(&l);
        } else {
            self.all.append(&card(near));
        }
    }

    fn row(&self, d: &Device, help: &str, ends: &gtk::Box) -> gtk::ListBoxRow {
        let start = gtk::Image::builder().icon_name(icon(d)).pixel_size(20).build();
        let r = fact(&d.name, help, ends);
        if let Some(words) = r.child() {
            r.set_child(gtk::Widget::NONE);
            words.set_hexpand(true);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
            line.append(&start);
            line.append(&words);
            r.set_child(Some(&line));
        }
        r
    }

    fn button(self: &Rc<Self>, d: &Device, words: &str) -> gtk::Button {
        let busy = self.busy.borrow().is_some();
        let this = self.busy.borrow().as_ref() == Some(&d.address);
        let b = gtk::Button::builder().valign(gtk::Align::Center).sensitive(!busy).build();
        if this {
            b.set_child(Some(&gtk::Spinner::builder().spinning(true).build()));
        } else {
            // As a child, so that the name below counts for screen readers and not only this word.
            b.set_child(Some(&gtk::Label::new(Some(words))));
        }
        b.update_property(&[Property::Label(&format!("{words}: {}", d.name))]);
        b
    }

    fn mine(self: &Rc<Self>, d: &Device) -> gtk::ListBoxRow {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let rename = icon_button("document-edit-symbolic", &format!("{} {}", tr("Rename"), d.name));
        let (me, dev) = (self.clone(), d.clone());
        rename.connect_clicked(move |_| {
            let (m, dv) = (me.clone(), dev.clone());
            me.write(&tr("A new name"), "", &dev.name, &tr("Rename"), move |t| {
                if let Some(t) = t {
                    m.act(move |b| async move { b.rename(&dv, &t).await });
                }
            });
        });
        ends.append(&rename);
        if d.connected && !["audio", "input"].iter().any(|k| d.icon.starts_with(k)) {
            let send = icon_button("send-to-symbolic", &format!("{} {}", tr("Send files to"), d.name));
            let dev = d.clone();
            send.connect_clicked(move |b| {
                let (window, dev) = (b.root().and_downcast::<gtk::Window>(), dev.clone());
                glib::spawn_future_local(async move {
                    let Ok(all) = gtk::FileDialog::builder().title(tr("Send files")).build().open_multiple_future(window.as_ref()).await
                    else {
                        return;
                    };
                    let all = all.iter::<gio::File>().flatten().filter_map(|f| f.path()).collect();
                    iterum_ui::send::files(window.as_ref(), all, Some(dev));
                });
            });
            ends.append(&send);
        }
        let forget = icon_button("user-trash-symbolic", &format!("{} {}", tr("Forget"), d.name));
        let (me, dev) = (self.clone(), d.clone());
        forget.connect_clicked(move |_| {
            let dv = dev.clone();
            me.act(move |b| async move { b.forget(&dv).await });
        });
        ends.append(&forget);
        let go = self.button(d, &if d.connected { tr("Disconnect") } else { tr("Connect") });
        let (me, dev) = (self.clone(), d.clone());
        go.connect_clicked(move |_| me.join(&dev));
        ends.append(&go);
        let help = match (d.connected, d.battery) {
            (true, Some(p)) => format!("{} · {} {p} %", tr("Connected"), tr("Battery")),
            (true, None) => tr("Connected"),
            _ => tr("Not connected"),
        };
        self.row(d, &help, &ends)
    }

    fn new_one(self: &Rc<Self>, d: &Device) -> gtk::ListBoxRow {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let go = self.button(d, &tr("Pair"));
        let (me, dev) = (self.clone(), d.clone());
        go.connect_clicked(move |_| me.join(&dev));
        ends.append(&go);
        self.row(d, "", &ends)
    }

    fn join(self: &Rc<Self>, d: &Device) {
        self.busy.replace(Some(d.address.clone()));
        self.draw();
        let d = d.clone();
        self.act(move |b| async move { if d.connected { b.leave(&d).await } else { b.join(&d).await } });
    }

    // -- questions

    fn ask(self: &Rc<Self>, name: &str, q: Question, answer: Answer) {
        if let Some(old) = self.question.take() {
            old.destroy();
        }
        match q {
            Question::Over => {}
            Question::Same(n) => self.yes_no(&tr("Is the same number there?"), &format!("{name}\n{n:06}"), &tr("Yes"), answer),
            Question::Allow => self.yes_no(&tr("Pair with this device?"), name, &tr("Pair"), answer),
            Question::Code => {
                self.write(
                    &tr("The code of the device"),
                    &format!("{name}. {}", tr("It is on its label or in its manual. Often it is 0000.")),
                    "",
                    &tr("Pair"),
                    answer,
                );
            }
            Question::TypeThere(code) => {
                let w = self.dialog(&tr("Type this on the device"), &format!("{name}. {}", tr("Then press Enter there.")));
                let l = gtk::Label::builder().label(&code).selectable(true).build();
                l.add_css_class("title");
                w.1.append(&l);
                self.show(w.0);
            }
        }
    }

    fn dialog(&self, head: &str, text: &str) -> (gtk::Window, gtk::Box) {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 14);
        for (e, m) in [
            (gtk::Box::set_margin_top as fn(&gtk::Box, i32), 20),
            (gtk::Box::set_margin_bottom, 20),
            (gtk::Box::set_margin_start, 22),
            (gtk::Box::set_margin_end, 22),
        ] {
            e(&b, m);
        }
        let t = gtk::Label::builder().label(head).wrap(true).xalign(0.0).build();
        t.add_css_class("heading");
        b.append(&t);
        if !text.is_empty() {
            b.append(&gtk::Label::builder().label(text).wrap(true).xalign(0.0).max_width_chars(40).build());
        }
        let w = gtk::Window::builder().modal(true).title(head).resizable(false).default_width(360).child(&b).build();
        w.set_transient_for(self.all.root().and_downcast::<gtk::Window>().as_ref());
        (w, b)
    }

    fn show(&self, w: gtk::Window) {
        w.present();
        self.question.replace(Some(w));
    }

    /// Buttons for no and yes. Closing the window is no.
    fn buttons(&self, w: &gtk::Window, b: &gtk::Box, yes: &str, said: Rc<dyn Fn(bool)>) {
        let line = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        let no = gtk::Button::with_label(&tr("Cancel"));
        let ok = gtk::Button::with_label(yes);
        ok.add_css_class("suggested-action");
        line.append(&no);
        line.append(&ok);
        b.append(&line);
        w.set_default_widget(Some(&ok));
        for (button, v) in [(&no, false), (&ok, true)] {
            let (s, w) = (said.clone(), w.downgrade());
            button.connect_clicked(move |_| {
                s(v);
                if let Some(w) = w.upgrade() {
                    w.destroy();
                }
            });
        }
        w.connect_close_request(move |_| {
            said(false);
            glib::Propagation::Proceed
        });
    }

    fn yes_no(&self, head: &str, text: &str, yes: &str, answer: Answer) {
        let (w, b) = self.dialog(head, text);
        let once = Cell::new(Some(answer));
        self.buttons(
            &w,
            &b,
            yes,
            Rc::new(move |v| {
                if let Some(a) = once.take() {
                    a(v.then(String::new))
                }
            }),
        );
        self.show(w);
    }

    fn write(&self, head: &str, text: &str, now: &str, yes: &str, answer: impl FnOnce(Option<String>) + 'static) {
        let (w, b) = self.dialog(head, text);
        let e = gtk::Entry::builder().text(now).activates_default(true).max_length(48).build();
        e.update_property(&[Property::Label(head)]);
        b.append(&e);
        let once = Cell::new(Some(answer));
        let words = e.clone();
        self.buttons(
            &w,
            &b,
            yes,
            Rc::new(move |v| {
                if let Some(a) = once.take() {
                    a(v.then(|| words.text().to_string()))
                }
            }),
        );
        self.show(w);
        e.grab_focus();
    }
}
