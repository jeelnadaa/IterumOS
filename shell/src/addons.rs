// SPDX-License-Identifier: GPL-3.0-or-later
//! What add-ons show on the bar. They run in `iterum-runtime`, a process of its own, which only exists while one
//! is switched on. Nothing an add-on does can stop the bar.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{glib, pango, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};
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
    lines: Vec<Line>,
}

/// One line of a menu. It stays when only its words change: GTK lets a pressed button wait for a quarter of a second
/// until it counts, and a new button in its place would lose the press.
struct Line {
    /// Empty when it only says something.
    id: String,
    icon: gtk::Image,
    text: gtk::Label,
    about: gtk::Label,
    button: Option<gtk::Button>,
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
    // Only put somewhere else: it goes on as it is.
    let same = |old: &Addons| old.used == set.used && old.allowed == set.allowed;
    if NOW.with_borrow(|n| n.set.as_ref().is_some_and(same)) {
        NOW.with_borrow_mut(|n| n.set = Some(set));
        show();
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
    let mut c = iterum_ui::alone::command("iterum-runtime");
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
    let there: RefCell<Vec<(String, Sign)>> = RefCell::default();
    let draw = move || {
        let Some(all) = weak.upgrade() else { return false };
        let mut there = there.borrow_mut();
        NOW.with_borrow(|n| {
            let now: Vec<(&String, &Value)> = n
                .set
                .iter()
                .flat_map(|s| s.used.iter().filter(|u| s.place(u).is_none()))
                .filter_map(|name| n.views.get_key_value(name))
                .collect();
            if !now.iter().map(|(name, _)| *name).eq(there.iter().map(|(name, _)| name)) {
                clear(&all);
                *there = now.iter().map(|(name, _)| ((*name).clone(), Sign::new(name))).collect();
                there.iter().for_each(|(_, s)| all.append(&s.button));
            }
            for ((name, v), (_, sign)) in now.iter().zip(there.iter()) {
                sign.say(name, v, upright);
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

/// What an add-on shows on the bar. It stays when only its words change, like a [`Line`].
struct Sign {
    button: gtk::Button,
    icon: gtk::Image,
    text: gtk::Label,
}

impl Sign {
    fn new(name: &str) -> Self {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let icon = gtk::Image::builder().pixel_size(16).build();
        let text = gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).build();
        line.append(&icon);
        line.append(&text);
        let button = gtk::Button::builder().child(&line).build();
        button.add_css_class("addon");
        let name = name.to_string();
        button.connect_clicked(move |_| {
            let has_menu = NOW.with_borrow(|n| n.views.get(&name).is_some_and(|v| v["menu"].as_array().is_some_and(|m| !m.is_empty())));
            if has_menu { open(&name) } else { click(&name, "") }
        });
        Self { button, icon, text }
    }

    fn say(&self, name: &str, v: &Value, upright: bool) {
        let (icon, words) = (text(v, "icon"), text(v, "text"));
        self.icon.set_icon_name(Some(icon));
        self.icon.set_visible(!icon.is_empty());
        // On a narrow bar only one of the two has room.
        self.text.set_visible(!words.is_empty() && (!upright || icon.is_empty()));
        self.text.set_max_width_chars(if upright { 5 } else { 22 });
        self.text.set_label(words);
        let tip = Some(text(v, "tip")).filter(|t| !t.is_empty()).unwrap_or(words);
        let tip = if tip.is_empty() { name } else { tip };
        self.button.set_tooltip_text(Some(tip));
        self.button.update_property(&[Property::Label(tip)]);
    }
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
    let none = Vec::new();
    let items = v["menu"].as_array().unwrap_or(&none);
    let mut lines = NOW.with_borrow_mut(|n| std::mem::take(&mut n.lines));
    // Opened again, or other lines than before: made anew.
    if new || !items.iter().map(|i| text(i, "id")).eq(lines.iter().map(|l| l.id.as_str())) {
        clear(&page);
        lines = items.iter().map(|i| Line::new(name, text(i, "id"), &page)).collect();
    }
    for (i, l) in items.iter().zip(&lines) {
        l.say(i);
    }
    NOW.with_borrow_mut(|n| n.lines = lines);
}

impl Line {
    fn new(addon: &str, id: &str, page: &gtk::Box) -> Self {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let icon = gtk::Image::builder().pixel_size(16).build();
        let label = |most| gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(most).build();
        let (text, about) = (label(40), label(44));
        about.add_css_class("muted");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        words.append(&text);
        words.append(&about);
        line.append(&icon);
        line.append(&words);
        // Without a name of its own a line only says something.
        let button = (!id.is_empty()).then(|| {
            let b = gtk::Button::builder().child(&line).build();
            b.add_css_class("menu-item");
            let (addon, id) = (addon.to_string(), id.to_string());
            b.connect_clicked(move |_| click(&addon, &id));
            page.append(&b);
            b
        });
        if button.is_none() {
            line.add_css_class("addon-line");
            page.append(&line);
        }
        Self { id: id.into(), icon, text, about, button }
    }

    fn say(&self, i: &Value) {
        let icon = if i["on"] == true { "object-select-symbolic" } else { text(i, "icon") };
        self.icon.set_icon_name(Some(icon));
        self.icon.set_visible(!icon.is_empty());
        self.text.set_label(text(i, "text"));
        self.about.set_label(text(i, "about"));
        self.about.set_visible(!text(i, "about").is_empty());
        if let Some(b) = &self.button {
            b.update_property(&[Property::Label(text(i, "text"))]);
        }
    }
}

/// An add-on on the wallpaper: what it would show on the bar, larger, and its menu below.
pub struct OnDesktop {
    window: gtk::Window,
}

impl crate::panel::Part for OnDesktop {
    fn close(&self) {
        self.window.destroy();
    }
    fn toggle(&self) {}
    fn window(&self) -> &gtk::Window {
        &self.window
    }
}

/// Those that stand on the desktop, on this screen.
pub fn on_desktop(app: &gtk::Application, monitor: &gtk::gdk::Monitor, set: &Addons) -> Vec<Box<dyn crate::panel::Part>> {
    let here = set.used.iter().filter_map(|u| Some((u, set.place(u)?)));
    here.map(|(name, at)| Box::new(OnDesktop::new(app, monitor, name, at)) as Box<dyn crate::panel::Part>).collect()
}

impl OnDesktop {
    fn new(app: &gtk::Application, monitor: &gtk::gdk::Monitor, name: &str, at: (f64, f64)) -> Self {
        let window = crate::panel::surface(app, &format!("addon-{name}"), Layer::Bottom);
        window.set_monitor(Some(monitor));
        for e in [Edge::Top, Edge::Left] {
            window.set_anchor(e, true);
        }
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        card.add_css_class("addon-card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let icon = gtk::Image::builder().pixel_size(24).build();
        let words = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(24).build();
        words.add_css_class("addon-words");
        head.append(&icon);
        head.append(&words);
        // A press opens its menu below, or tells it, as on the bar.
        let sign = gtk::Button::builder().child(&head).build();
        sign.add_css_class("flat");
        let page = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let open = Rc::new(std::cell::Cell::new(false));
        card.append(&sign);
        card.append(&page);
        let arrange = {
            let (weak, card, name) = (window.downgrade(), card.clone(), monitor.connector());
            Rc::new(move || {
                let Some(w) = weak.upgrade() else { return };
                // The place is a share of the room that is left beside the bars. So it is never outside of the screen,
                // also when its menu is open.
                let s = shell();
                let st = s.desk.state();
                let here = st.screens.iter().find(|x| name.as_ref().is_some_and(|n| *n == x.name)).or(st.screens.first());
                let Some(room) = here.map(|x| x.usable) else { return };
                let size = card.preferred_size().1;
                let margin = |share: f64, all: i32, own: i32| (share * f64::from((all - own).max(0))).round() as i32;
                w.set_margin(Edge::Left, margin(at.0, room.2, size.width()));
                w.set_margin(Edge::Top, margin(at.1, room.3, size.height()));
            })
        };
        let (me, list, now_open, again) = (name.to_string(), page.clone(), open.clone(), arrange.clone());
        sign.connect_clicked(move |_| {
            if list.first_child().is_some() {
                now_open.set(!now_open.get());
                list.set_visible(now_open.get());
                again();
            } else {
                click(&me, "");
            }
        });
        window.set_child(Some(&card));
        let (weak, who) = (window.downgrade(), name.to_string());
        let lines: RefCell<Vec<Line>> = RefCell::default();
        let draw = move || {
            let Some(w) = weak.upgrade() else { return false };
            // Nothing is seen of it until it has said something.
            let Some(v) = NOW.with_borrow(|n| n.views.get(&who).cloned()) else { return true };
            let picture = text(&v, "icon");
            icon.set_icon_name(Some(picture));
            icon.set_visible(!picture.is_empty());
            let (long, short) = (text(&v, "tip"), text(&v, "text"));
            words.set_label(if short.is_empty() { long } else { short });
            let none = Vec::new();
            let items = v["menu"].as_array().unwrap_or(&none);
            let mut lines = lines.borrow_mut();
            if !items.iter().map(|i| text(i, "id")).eq(lines.iter().map(|l| l.id.as_str())) {
                clear(&page);
                *lines = items.iter().map(|i| Line::new(&who, text(i, "id"), &page)).collect();
            }
            items.iter().zip(lines.iter()).for_each(|(i, l)| l.say(i));
            page.set_visible(open.get() && !items.is_empty());
            sign.update_property(&[Property::Label(if long.is_empty() { short } else { long })]);
            w.update_property(&[Property::Label(if long.is_empty() { short } else { long })]);
            arrange();
            w.present();
            true
        };
        draw();
        NOW.with_borrow_mut(|n| n.listeners.push(Box::new(draw)));
        Self { window }
    }
}
