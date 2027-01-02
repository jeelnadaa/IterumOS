// SPDX-License-Identifier: GPL-3.0-or-later
//! Signs on the bar while a program uses the microphone or the camera (SPEC section 10). They come from the
//! sound system and the kernel, so no program can leave them out.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_system::privacy::{self, Log, What};
use iterum_system::sound::{Sound, Way};
use iterum_ui::tr;

use crate::shell;

thread_local! {
    static LOG: RefCell<Option<Log>> = const { RefCell::new(None) };
    /// Who sees the screen now: our own recording, and another PC.
    static SCREEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Writes down who uses something now, for the page about privacy.
fn log(what: What, who: &[String]) {
    LOG.with_borrow_mut(|l| l.get_or_insert_with(|| Log::new(privacy::file())).update(what, who));
}

/// Somebody began or stopped to see the screen.
pub fn screen(who: &str, on: bool) {
    let all = SCREEN.with_borrow_mut(|s| {
        s.retain(|w| w != who);
        if on {
            s.push(who.into());
        }
        s.clone()
    });
    log(What::Screen, &all);
}

type Listener = Box<dyn Fn(bool) -> bool>;

thread_local! {
    static CAMERA: Cell<bool> = const { Cell::new(false) };
    static LISTENERS: RefCell<Vec<Listener>> = const { RefCell::new(Vec::new()) };
}

/// Watches the cameras of this PC from now on.
pub fn start() {
    let (send, got) = crate::status::async_pipe();
    std::thread::spawn(move || {
        // A PC without a folder for devices has no cameras either.
        let _ = iterum_system::camera::watch(Path::new("/dev"), |on| {
            send((on, if on { iterum_system::camera::who(Path::new("/dev")) } else { vec![] }));
            true
        });
    });
    glib::spawn_future_local(async move {
        while let Some((on, who)) = got.next().await {
            // One that belongs to the system or to somebody else has no name here, but it was there.
            log(What::Camera, &if on && who.is_empty() { vec![tr("A program")] } else { who });
            CAMERA.set(on);
            let all = LISTENERS.take();
            let still: Vec<Listener> = all.into_iter().filter(|l| l(on)).collect();
            LISTENERS.with_borrow_mut(|l| drop(l.splice(0..0, still)));
        }
    });
}

fn sign(icon: &str) -> gtk::Button {
    let image = gtk::Image::builder().icon_name(icon).pixel_size(16).build();
    let b = gtk::Button::builder().child(&image).visible(false).build();
    b.add_css_class("using");
    b
}

pub fn microphone() -> gtk::Widget {
    let b = sign("audio-input-microphone-symbolic");
    // The page with every program that records.
    b.connect_clicked(|_| shell().open_settings("sound"));
    let busy = Rc::new(Cell::new(false));
    let weak = b.downgrade();
    let look = Rc::new(move || {
        let Some(b) = weak.upgrade() else { return false };
        if busy.replace(true) {
            return true;
        }
        let busy = busy.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(Sound::read).await;
            busy.set(false);
            let mut who: Vec<String> = match now {
                Ok(Ok(s)) => s.streams.iter().filter(|p| p.way == Way::Input && !p.muted).map(|p| p.program.clone()).collect(),
                _ => vec![],
            };
            who.sort();
            who.dedup();
            log(What::Microphone, &who);
            b.set_visible(!who.is_empty());
            let text = format!("{} {}", tr("The microphone is used by"), who.join(", "));
            b.set_tooltip_text(Some(&text));
            b.update_property(&[Property::Label(&text)]);
        });
        true
    });
    look();
    shell().status.follow_sound_changes(move || look());
    b.upcast()
}

pub fn camera() -> gtk::Widget {
    let b = sign("camera-web-symbolic");
    let text = tr("A program uses the camera");
    b.set_tooltip_text(Some(&text));
    b.update_property(&[Property::Label(&text)]);
    b.set_visible(CAMERA.get());
    let weak = b.downgrade();
    LISTENERS.with_borrow_mut(|l| {
        l.push(Box::new(move |on| {
            let Some(b) = weak.upgrade() else { return false };
            b.set_visible(on);
            true
        }));
    });
    b.upcast()
}
