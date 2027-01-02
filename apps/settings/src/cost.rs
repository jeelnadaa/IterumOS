// SPDX-License-Identifier: GPL-3.0-or-later
//! What the look costs on this PC, measured, and how to make it lighter (SPEC section 5.11).

use std::rc::Rc;
use std::time::Duration;

use gtk::{gio, glib, prelude::*};
use iterum_components::{Effects, Theme, Windows};
use iterum_ipc::{Client, Reply, Request, Speed};
use iterum_schema::Value;
use iterum_ui::controls::fact;
use iterum_ui::{Live, tr, tr_later};

/// For so long the desktop draws everything again and again.
const MEASURE_MS: u32 = 500;

/// How long one picture takes, with everything that is on the screen now, and how long it may take.
fn measure() -> Option<(f64, f64)> {
    let mut c = Client::connect().ok()?;
    let Ok(Reply::State(state)) = c.ask(&Request::State) else { return None };
    let room = state.screens.iter().map(|s| 1000.0 / s.refresh.max(1.0)).fold(f64::INFINITY, f64::min);
    c.ask(&Request::Measure { ms: MEASURE_MS }).ok()?;
    std::thread::sleep(Duration::from_millis(u64::from(MEASURE_MS) + 80));
    match c.ask(&Request::Speed) {
        Ok(Reply::Speed(Speed { frames, draw_ms, .. })) if frames > 3 => Some((draw_ms, room)),
        _ => None,
    }
}

/// What can be given up: first what costs most and is seen least.
fn next(live: &Live) -> Option<(&'static str, &'static str, &'static str, Value)> {
    let (t, w): (Theme, Windows) = (live.get(), live.get());
    let glass = t.material == iterum_components::Material::Glass && w.blur;
    if glass && t.effects != Effects::Light {
        return Some((tr_later("glass shows only the wallpaper"), "theme", "effects", Value::Text("light".into())));
    }
    if glass && w.blur_passes > 2 {
        return Some((tr_later("the blur is less soft"), "windows", "blur-passes", Value::Int(2)));
    }
    if w.shadow {
        return Some((tr_later("windows have no shadow"), "windows", "shadow", Value::Bool(false)));
    }
    if w.blur && glass {
        return Some((tr_later("nothing shines through softly"), "windows", "blur", Value::Bool(false)));
    }
    if !t.reduce_motion {
        return Some((tr_later("less moves"), "theme", "reduce-motion", Value::Bool(true)));
    }
    None
}

pub fn row(live: &Live) -> gtk::ListBoxRow {
    let words = gtk::Label::builder().xalign(1.0).wrap(true).build();
    words.set_accessible_role(gtk::AccessibleRole::Status);
    let ask = gtk::Button::builder().label(tr("Measure")).valign(gtk::Align::Center).build();
    let less = gtk::Button::builder().label(tr("Make it lighter")).valign(gtk::Align::Center).build();
    let both = gtk::Box::builder().spacing(8).build();
    both.append(&words);
    both.append(&ask);
    both.append(&less);
    let show: Rc<dyn Fn(Option<&'static str>)> = {
        let (words, ask, less) = (words.clone(), ask.clone(), less.clone());
        Rc::new(move |given: Option<&'static str>| {
            ask.set_sensitive(false);
            less.set_sensitive(false);
            let (words, ask, less) = (words.clone(), ask.clone(), less.clone());
            glib::spawn_future_local(async move {
                let found = gio::spawn_blocking(measure).await.ok().flatten();
                let cost = match found {
                    // As a share of the time there is, because nobody knows what a millisecond is.
                    Some((took, room)) => format!("{took:.1} ms · {:.0} %", took / room * 100.0),
                    None => tr("It can't be measured now"),
                };
                words.set_label(&given.map_or_else(|| cost.clone(), |g| format!("{cost}\n{}", tr(g))));
                ask.set_sensitive(true);
                less.set_sensitive(true);
            });
        })
    };
    let s = show.clone();
    ask.connect_clicked(move |_| s(None));
    let live = live.clone();
    less.connect_clicked(move |b| match next(&live) {
        Some((given, part, key, v)) => match live.set(part, key, Some(v)) {
            Ok(()) => show(Some(given)),
            Err(e) => eprintln!("{e}"),
        },
        None => b.set_sensitive(false),
    });
    fact(&tr("What this look costs"), &tr("The time for one picture, and its share of the time there is for it. Less saves battery"), &both)
}
