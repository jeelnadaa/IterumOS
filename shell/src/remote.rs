// SPDX-License-Identifier: GPL-3.0-or-later
//! Lets another PC see and use this one while that is switched on, and shows on the bar when somebody does.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{glib, prelude::*};
use iterum_components::Remote;
use iterum_system::remote;
use iterum_ui::tr;

use crate::shell;

thread_local! {
    static RUNS: RefCell<Option<Child>> = const { RefCell::new(None) };
    static AS: RefCell<Option<Remote>> = const { RefCell::new(None) };
    /// How many are looking now.
    static THERE: Cell<u32> = const { Cell::new(0) };
    static SIGNS: RefCell<Vec<glib::WeakRef<gtk::Button>>> = const { RefCell::new(Vec::new()) };
}

pub fn start() {
    look();
    std::mem::forget(shell().live.on_change(|_| look()));
    // It can end by itself, and then it is started again, but not in a hurry.
    glib::timeout_add_seconds_local(10, || {
        let ended = RUNS.with_borrow_mut(|r| r.as_mut().is_some_and(|c| c.try_wait().is_ok_and(|e| e.is_some())));
        if ended {
            RUNS.take();
            AS.take();
            people(0);
            look();
        }
        glib::ControlFlow::Continue
    });
}

fn end() {
    if let Some(mut c) = RUNS.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    people(0);
}

fn look() {
    let wanted = Some(shell().live.get::<Remote>()).filter(|r| r.enabled);
    if AS.with_borrow(|a| *a == wanted) {
        return;
    }
    AS.replace(wanted.clone());
    end();
    let Some(set) = wanted else { return };
    let started = remote::prepare(&set.address).and_then(|config| {
        let mut c = iterum_ui::alone::command("wayvnc");
        c.arg("--config").arg(config).stdin(Stdio::null());
        if set.only_look {
            c.arg("--disable-input");
        }
        c.spawn().map_err(|e| format!("wayvnc: {e}"))
    });
    match started {
        Ok(c) => {
            RUNS.replace(Some(c));
            follow();
        }
        Err(e) => shell().notes.say("computer", &tr("Others can't see this PC"), &tr(&e), &[], |_| {}),
    }
}

/// Hears who comes and goes.
fn follow() {
    let (tell, told): (_, Receiver<serde_json::Value>) = channel();
    std::thread::spawn(move || {
        let c = iterum_ui::alone::command("wayvncctl")
            .args(["--wait", "--json", "event-receive"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut c) = c else { return };
        if let Some(out) = c.stdout.take() {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if serde_json::from_str(&l).is_ok_and(|v| tell.send(v).is_err()) {
                    break;
                }
            }
        }
        let _ = c.kill();
        let _ = c.wait();
    });
    glib::timeout_add_local(Duration::from_millis(400), move || {
        loop {
            match told.try_recv() {
                Ok(v) => heard(&v),
                Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return glib::ControlFlow::Break,
            }
        }
    });
}

fn heard(v: &serde_json::Value) {
    let p = &v["params"];
    let n = p["connection_count"].as_u64().unwrap_or(0) as u32;
    match v["method"].as_str() {
        Some("client-connected") => {
            people(n);
            let from = p["address"].as_str().unwrap_or("?").to_string();
            let buttons = [("end", tr("Disconnect"))];
            shell().notes.say("computer", &tr("Somebody sees this PC"), &from, &buttons, |b| {
                if b == "end" {
                    throw_out();
                }
            });
        }
        Some("client-disconnected") => people(n),
        _ => {}
    }
}

/// Ends it for everybody who is connected, and leaves it switched off until it is switched on again.
fn throw_out() {
    if let Err(e) = shell().live.set("remote", "enabled", Some(iterum_ui::Value::Bool(false))) {
        eprintln!("{e}");
    }
}

fn people(n: u32) {
    THERE.set(n);
    crate::using::screen(&tr("Another PC"), n > 0);
    SIGNS.with_borrow_mut(|s| {
        s.retain(|b| b.upgrade().is_some());
        s.iter().filter_map(glib::WeakRef::upgrade).for_each(|b| b.set_visible(n > 0));
    });
}

/// Stands on the bar as long as somebody looks. A click ends it.
pub fn sign() -> gtk::Widget {
    let picture = gtk::Image::builder().icon_name("computer-symbolic").pixel_size(16).build();
    let b =
        gtk::Button::builder().child(&picture).visible(THERE.get() > 0).tooltip_text(tr("Somebody sees this PC. Click to end.")).build();
    b.update_property(&[Property::Label(&tr("Somebody sees this PC. Click to end."))]);
    b.add_css_class("using");
    b.connect_clicked(|_| throw_out());
    SIGNS.with_borrow_mut(|s| s.push(b.downgrade()));
    b.upcast()
}
