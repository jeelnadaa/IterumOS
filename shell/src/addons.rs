// SPDX-License-Identifier: GPL-3.0-or-later
//! What add-ons show on the bar. They run in `iterum-runtime`, a process of its own, which only exists while one
//! is switched on. Nothing an add-on does can stop the bar.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{glib, pango, prelude::*};
use iterum_components::Addons;
use iterum_ui::tr;
use serde_json::{Value, json};

use crate::panel::{Menu, Place, clear};
use crate::shell;

type Listener = Box<dyn Fn() -> bool>;

#[derive(Default)]
struct Runtime {
    child: Option<(Child, ChildStdin)>,
    /// Counts the starts, so that the end of an old one isn't taken for that of the new one.
    round: u32,
    set: Option<Addons>,
    views: HashMap<String, Value>,
    listeners: Vec<Listener>,
    /// Of which add-on it is, the menu, and what is in it.
    menu: Option<(String, Rc<Menu>, gtk::Box)>,
}

thread_local! {
    static NOW: RefCell<Runtime> = RefCell::default();
}

pub fn start() {
    follow();
    // It lives as long as the shell.
    std::mem::forget(shell().live.on_change(|changed| {
        if changed.contains(&"addons") {
            follow();
        }
    }));
}

/// Starts the add-ons that are switched on, and ends the others.
fn follow() {
    let set: Addons = shell().live.get();
    if NOW.with_borrow(|n| n.set.as_ref() == Some(&set)) {
        return;
    }
    let old = NOW.with_borrow_mut(|n| {
        n.set = Some(set.clone());
        n.round += 1;
        n.views.clear();
        n.child.take()
    });
    if let Some((mut c, input)) = old {
        drop(input);
        let _ = c.kill();
        std::thread::spawn(move || c.wait());
    }
    show();
    if set.used.is_empty() {
        return;
    }
    let mut c = Command::new("iterum-runtime");
    c.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = match c.spawn() {
        Ok(c) => c,
        Err(e) => return eprintln!("Add-ons don't start: {e}"),
    };
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return };
    let round = NOW.with_borrow_mut(|n| {
        n.child = Some((child, input));
        n.round
    });
    let (send, got) = crate::status::async_pipe();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            send(serde_json::from_str::<Value>(&line).ok());
        }
        send(None);
    });
    glib::spawn_future_local(async move {
        while let Some(Some(v)) = got.next().await {
            if NOW.with_borrow(|n| n.round != round) {
                return;
            }
            take(&v);
        }
    });
}

fn take(v: &Value) {
    let Some(name) = v["addon"].as_str().map(String::from) else { return };
    if let Some(e) = v["ended"].as_str() {
        NOW.with_borrow_mut(|n| n.views.remove(&name));
        let title = format!("{} {}", v["title"].as_str().unwrap_or(&name), tr("was stopped"));
        let buttons = [("open", tr("Show add-ons"))];
        shell().notes.say("application-x-addon", &title, &format!("{}: {e}.", tr("Reason")), &buttons, |_| shell().open_settings("addons"));
    } else if let Some(t) = v.get("tell") {
        let title = format!("{} ({name})", t["title"].as_str().unwrap_or_default());
        shell().notes.say("application-x-addon", &title, t["text"].as_str().unwrap_or_default(), &[], |_| {});
        return;
    } else if v["view"].is_object() {
        NOW.with_borrow_mut(|n| n.views.insert(name.clone(), v["view"].clone()));
        fill_menu(&name, false);
    }
    show();
}

fn show() {
    let all = NOW.with_borrow_mut(|n| std::mem::take(&mut n.listeners));
    let still: Vec<Listener> = all.into_iter().filter(|l| l()).collect();
    NOW.with_borrow_mut(|n| {
        drop(n.listeners.splice(0..0, still));
    });
}

fn click(name: &str, id: &str) {
    NOW.with_borrow_mut(|n| {
        if let Some((_, input)) = &mut n.child {
            // When it has just ended, there is nobody to tell.
            let _ = writeln!(input, "{}", json!({ "addon": name, "click": id }));
        }
    });
}

/// The signs of all add-ons, for one bar.
pub fn signs(upright: bool) -> gtk::Widget {
    let all = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
    let weak = all.downgrade();
    let draw = move || {
        let Some(all) = weak.upgrade() else { return false };
        clear(&all);
        NOW.with_borrow(|n| {
            for name in n.set.iter().flat_map(|s| &s.used) {
                if let Some(v) = n.views.get(name) {
                    all.append(&sign(name, v, upright));
                }
            }
        });
        true
    };
    draw();
    NOW.with_borrow_mut(|n| n.listeners.push(Box::new(draw)));
    all.upcast()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn sign(name: &str, v: &Value, upright: bool) -> gtk::Widget {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let (icon, words) = (text(v, "icon"), text(v, "text"));
    // On a narrow bar only one of the two has room.
    if !icon.is_empty() {
        line.append(&gtk::Image::builder().icon_name(icon).pixel_size(16).build());
    }
    if !words.is_empty() && (!upright || icon.is_empty()) {
        let l =
            gtk::Label::builder().label(words).ellipsize(pango::EllipsizeMode::End).max_width_chars(if upright { 5 } else { 22 }).build();
        line.append(&l);
    }
    let b = gtk::Button::builder().child(&line).build();
    b.add_css_class("addon");
    let tip = Some(text(v, "tip")).filter(|t| !t.is_empty()).unwrap_or(words);
    let tip = if tip.is_empty() { name } else { tip };
    b.set_tooltip_text(Some(tip));
    b.update_property(&[Property::Label(tip)]);
    let name = name.to_string();
    let has_menu = v["menu"].as_array().is_some_and(|m| !m.is_empty());
    b.connect_clicked(move |_| if has_menu { open(&name) } else { click(&name, "") });
    b.upcast()
}

fn open(name: &str) {
    let (m, other) = NOW.with_borrow_mut(|n| {
        let (which, m, _) = n.menu.get_or_insert_with(|| {
            let page = gtk::Box::new(gtk::Orientation::Vertical, 2);
            page.set_size_request(260, -1);
            page.add_css_class("sheet");
            (String::new(), Menu::new(&shell().app, "addon", Place::End, &page), page)
        });
        let other = which != name;
        *which = name.into();
        (m.clone(), other)
    });
    fill_menu(name, true);
    if other { m.open() } else { m.toggle() }
}

/// Draws the menu again when its add-on has something new to show.
fn fill_menu(name: &str, new: bool) {
    let now = NOW.with_borrow(|n| {
        let (which, m, page) = n.menu.as_ref()?;
        let shown = which == name && (new || m.is_open());
        n.views.get(name).filter(|_| shown).map(|v| (page.clone(), v.clone()))
    });
    let Some((page, v)) = now else { return };
    clear(&page);
    for i in v["menu"].as_array().into_iter().flatten() {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let icon = if i["on"] == true { "object-select-symbolic" } else { text(i, "icon") };
        if !icon.is_empty() {
            line.append(&gtk::Image::builder().icon_name(icon).pixel_size(16).build());
        }
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        words.append(
            &gtk::Label::builder().label(text(i, "text")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(40).build(),
        );
        if !text(i, "about").is_empty() {
            let l =
                gtk::Label::builder().label(text(i, "about")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(44).build();
            l.add_css_class("muted");
            words.append(&l);
        }
        line.append(&words);
        let id = text(i, "id").to_string();
        // Without a name of its own a line only says something.
        if id.is_empty() {
            line.add_css_class("addon-line");
            page.append(&line);
            continue;
        }
        let b = gtk::Button::builder().child(&line).build();
        b.add_css_class("menu-item");
        b.update_property(&[Property::Label(text(i, "text"))]);
        let name = Rc::new(name.to_string());
        b.connect_clicked(move |_| click(&name, &id));
        page.append(&b);
    }
}
