// SPDX-License-Identifier: GPL-3.0-or-later
//! "What is this?" beside a setting: what it does, what it can be, how it stands in a file, and a moment of
//! seeing it on the real desktop (SPEC section 7).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{glib, prelude::*};
use iterum_schema::{ComponentInfo, Kind, Setting, Value};

use crate::controls::{named_button, own_origin};
use crate::{Live, tr};

/// How long the desktop shows the other value.
const MOMENT: Duration = Duration::from_millis(3000);

/// Another value that can be told apart from this one, or nothing when there is none that is harmless.
pub fn another(info: &ComponentInfo, s: &Setting, now: &Value) -> Option<Value> {
    // A screen that is off or a keyboard without letters is no demonstration.
    if ["Input", "System", "Programs"].contains(&info.group) {
        return None;
    }
    match (s.kind, now) {
        (Kind::Bool, Value::Bool(b)) => Some(Value::Bool(!b)),
        (Kind::Choice(all), Value::Text(t)) => {
            let at = all.iter().position(|c| c.value == t)?;
            Some(Value::Text(all[(at + 1) % all.len()].value.into())).filter(|v| v != now)
        }
        (Kind::Int { min, max, .. }, Value::Int(n)) => {
            // Half as much again, or half as much where that is too much.
            let step = ((n - min).max((max - min) / 8) / 2).max(1);
            Some(Value::Int(if n + step <= max { n + step } else { (n - step).max(min) })).filter(|v| v != now)
        }
        (Kind::Float { min, max, .. }, Value::Float(n)) => {
            let step = (n - min).max((max - min) / 8.0) / 2.0;
            Some(Value::Float(if n + step <= max { n + step } else { (n - step).max(min) })).filter(|v| v != now)
        }
        _ => None,
    }
}

fn line(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).max_width_chars(46).build();
    classes.iter().for_each(|c| l.add_css_class(c));
    l
}

pub fn button(live: &Live, info: &'static ComponentInfo, setting: &'static Setting) -> gtk::MenuButton {
    let name = format!("{} {}", tr("What is this?"), tr(setting.title));
    let b =
        gtk::MenuButton::builder().child(&gtk::Label::new(Some("?"))).valign(gtk::Align::Center).tooltip_text(tr("What is this?")).build();
    b.add_css_class("flat");
    b.add_css_class("about");
    b.update_property(&[Property::Label(&name)]);
    // Tab goes from setting to setting, not to a question mark in between. With the keyboard it is F1.
    b.set_focusable(false);
    if let Some(inner) = b.first_child() {
        inner.set_focusable(false);
    }
    let popover = gtk::Popover::new();
    b.set_popover(Some(&popover));
    let live = live.clone();
    popover.connect_show(move |p| p.set_child(Some(&content(&live, info, setting))));
    b
}

fn content(live: &Live, info: &'static ComponentInfo, setting: &'static Setting) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        m(column.upcast_ref(), 8);
    }
    column.append(&line(&tr(setting.title), &["heading"]));
    let help = line("", &[]);
    help.set_markup(&crate::controls::with_code(&tr(setting.help)));
    column.append(&help);
    let now = live.value(info.name, setting.key);
    match setting.kind {
        Kind::Choice(all) => {
            for c in all.iter().take(8) {
                let mark = if now == Value::Text(c.value.into()) { "●" } else { "○" };
                column.append(&line(&format!("{mark}  {}", tr(&c.help.replace('\n', " "))), &["small"]));
            }
        }
        Kind::Int { min, max, unit, .. } => column.append(&line(&format!("{} {min} – {max} {unit}", tr("From")), &["small", "muted"])),
        Kind::Float { min, max, unit, .. } => column.append(&line(&format!("{} {min} – {max} {unit}", tr("From")), &["small", "muted"])),
        _ => {}
    }
    let code = iterum_config::snippet(info, setting, &now);
    let few: Vec<&str> = code.trim_end().lines().take(6).collect();
    let text = gtk::Label::builder().label(few.join("\n")).xalign(0.0).selectable(true).build();
    text.add_css_class("code");
    column.append(&text);

    let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(other) = another(info, setting, &now) {
        let b = named_button(&tr("Show me"), &format!("{}: {}", tr("Show me for a moment"), tr(setting.title)));
        b.set_tooltip_text(Some(&tr("Changes it on this PC for three seconds, and then back")));
        let live = live.clone();
        let running = Rc::new(Cell::new(false));
        b.connect_clicked(move |b| {
            if running.replace(true) {
                return;
            }
            // What the theme says stays with the theme.
            let own = live.with(|c| c.origin(info.name, setting.key) == own_origin(c.scope()));
            let before = own.then(|| live.value(info.name, setting.key));
            if live.set(info.name, setting.key, Some(other.clone())).is_err() {
                running.set(false);
                return;
            }
            b.set_sensitive(false);
            let (live, running, b, other) = (live.clone(), running.clone(), b.clone(), other.clone());
            glib::timeout_add_local_once(MOMENT, move || {
                running.set(false);
                b.set_sensitive(true);
                // Somebody may have changed it in the meantime, and that counts.
                if live.value(info.name, setting.key) == other
                    && let Err(e) = live.set(info.name, setting.key, before)
                {
                    eprintln!("{}.{} can't go back: {e}", info.name, setting.key);
                }
            });
        });
        ends.append(&b);
    }
    let more = named_button(&tr("More in the guide"), &tr("More in the guide"));
    more.connect_clicked(move |_| {
        let page = format!("part-{}", info.name);
        if let Err(e) = std::process::Command::new("iterum-guide").arg(page).stdin(std::process::Stdio::null()).spawn() {
            eprintln!("The guide doesn't start: {e}");
        }
    });
    ends.append(&more);
    column.append(&ends);
    column.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_demonstration_is_allowed_and_different() {
        let config = iterum_components::load();
        let mut shown = 0;
        for i in iterum_components::all() {
            for s in &i.settings {
                let Some(now) = config.values(i.name).and_then(|v| v.get(s.key)) else { continue };
                if let Some(v) = another(i, s, now) {
                    assert_ne!(v, *now, "{}.{}", i.name, s.key);
                    assert!(s.check(v.clone()).is_ok(), "{}.{} can't be {v:?}", i.name, s.key);
                    shown += 1;
                }
            }
        }
        // 145 when this was written. It only has to notice when most of them get lost.
        assert!(shown > 100, "only {shown}");
        let screens = iterum_components::all().into_iter().find(|i| i.name == "mouse").unwrap();
        assert!(another(screens, &screens.settings[0], &screens.settings[0].default).is_none(), "nothing people need to go back");
    }
}
