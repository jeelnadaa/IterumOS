// SPDX-License-Identifier: GPL-3.0-or-later
//! The taskbar, and the pieces the menu bar shares with it.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use iterum_components::{Align, BarItem, Edge as Side, Grouping, Hiding, Taskbar};
use iterum_ipc::{Request, State, Target, Window};
use iterum_schema::Choice;
use iterum_ui::tr;

use crate::desk::Guard;
use crate::panel::{self, Hider, Kept, Part, mark};
use crate::shell;

pub struct Bar {
    window: gtk::Window,
    _guards: Vec<Guard>,
    _hider: Option<Rc<Hider>>,
    items: Vec<(BarItem, gtk::Widget)>,
}

impl Part for Bar {
    fn close(&self) {
        self.window.destroy();
    }
    fn toggle(&self) {
        self.window.set_visible(!self.window.is_visible());
    }
    fn window(&self) -> &gtk::Window {
        &self.window
    }
    fn items(&self) -> Vec<(BarItem, f64)> {
        let (w, h) = (f64::from(self.window.width()), f64::from(self.window.height()));
        let middle = |i: &gtk::Widget| {
            let b = i.compute_bounds(&self.window)?;
            let (x, y) = (f64::from(b.x() + b.width() / 2.0), f64::from(b.y() + b.height() / 2.0));
            Some(if h > w { y / h } else { x / w.max(1.0) })
        };
        self.items.iter().filter(|(_, i)| i.is_visible()).filter_map(|(n, i)| Some((*n, middle(i)?))).collect()
    }
}

/// A button for a bar, with a name for screen readers.
pub fn button(name: &str, child: &impl IsA<gtk::Widget>) -> gtk::Button {
    let b = gtk::Button::builder().child(child).tooltip_text(name).focus_on_click(false).build();
    b.update_property(&[Property::Label(name)]);
    b
}

/// The name of a program as a class, so that a style can mean only this one: `.taskbar .app.firefox`.
pub fn program_class(b: &gtk::Button, id: &str) {
    let plain = |t: &str| t.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "-");
    // Some programs never say what they are called, and others only after their window is there.
    for class in [plain(id), plain(id.rsplit('.').next().unwrap_or(id))].iter().filter(|c| !c.is_empty()) {
        b.add_css_class(class);
    }
}

fn icon(name: &str, size: i32) -> gtk::Image {
    gtk::Image::builder().icon_name(name).pixel_size(size).build()
}

/// The logo in the colour of the text, with its amber square. On an amber ground the square follows the text.
pub fn logo(size: i32) -> gtk::DrawingArea {
    let a =
        gtk::DrawingArea::builder().content_width(size).content_height(size).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    a.add_css_class("logo");
    a.set_draw_func(|a, cx, w, h| {
        use std::f64::consts::{PI, TAU};
        let k = f64::from(w.min(h)) / 64.0;
        cx.scale(k, k);
        let round = |x: f64, y: f64, w: f64, h: f64, r: f64| {
            cx.new_sub_path();
            cx.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
            cx.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
            cx.arc(x + r, y + h - r, r, PI / 2.0, PI);
            cx.arc(x + r, y + r, r, PI, 1.5 * PI);
            cx.close_path();
        };
        let c = a.color();
        cx.set_source_rgba(f64::from(c.red()), f64::from(c.green()), f64::from(c.blue()), f64::from(c.alpha()));
        round(8.0, 10.0, 14.0, 44.0, 4.0);
        round(28.0, 10.0, 6.0, 44.0, 2.5);
        cx.new_sub_path();
        cx.arc(48.5, 23.0, 7.0, 0.0, TAU);
        let _ = cx.fill();
        round(41.5, 35.0, 14.0, 14.0, 3.2);
        let lit = a.ancestor(gtk::Button::static_type()).is_some_and(|b| b.has_css_class("lit"));
        if !(lit && crate::style::frame_of(&shell().live).is_some()) {
            cx.set_source_rgb(0.949, 0.690, 0.118);
        }
        let _ = cx.fill();
    });
    a
}

impl Bar {
    pub fn new(app: &gtk::Application, monitor: &gdk::Monitor, set: &Taskbar) -> Self {
        let window = panel::surface(app, "taskbar", Layer::Top);
        panel::stretch(&window);
        window.set_monitor(Some(monitor));
        let upright = matches!(set.position, Side::Left | Side::Right);
        let size = set.height as i32;
        let along = if upright { [Edge::Top, Edge::Bottom] } else { [Edge::Left, Edge::Right] };
        window.set_anchor(panel::edge(set.position), true);
        for e in along {
            window.set_anchor(e, true);
        }
        let margin = set.margin as i32;
        if set.autohide == Hiding::Never {
            window.set_exclusive_zone(size + margin);
        } else {
            window.set_exclusive_zone(0);
        }
        if upright {
            window.set_default_size(size + margin, -1)
        } else {
            window.set_default_size(-1, size + margin)
        }

        let way = if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
        let bar = gtk::CenterBox::builder().orientation(way).build();
        bar.add_css_class("bar");
        bar.add_css_class(match set.position {
            Side::Bottom => "edge-bottom",
            Side::Top => "edge-top",
            Side::Left => "edge-left",
            Side::Right => "edge-right",
        });
        if upright {
            bar.add_css_class("upright");
        }
        if margin > 0 {
            bar.add_css_class("afloat");
            // The space around it belongs to the bar too: the edge of the screen is easy to hit, so
            // a click there counts for the button beside it.
            for (side, set_margin) in [
                (Side::Top, gtk::prelude::WidgetExt::set_margin_top as fn(&gtk::CenterBox, i32)),
                (Side::Bottom, gtk::prelude::WidgetExt::set_margin_bottom),
                (Side::Left, gtk::prelude::WidgetExt::set_margin_start),
                (Side::Right, gtk::prelude::WidgetExt::set_margin_end),
            ] {
                let inner = matches!(
                    (set.position, side),
                    (Side::Bottom, Side::Top) | (Side::Top, Side::Bottom) | (Side::Left, Side::Right) | (Side::Right, Side::Left)
                );
                if !inner {
                    set_margin(&bar, margin);
                }
            }
            clicks_at_the_edge(&window, &bar);
        }
        if upright {
            bar.set_size_request(size, -1)
        } else {
            bar.set_size_request(-1, size)
        }

        // "Space" splits the bar. With the programs in the middle, everything before
        // the first space goes to the center and the rest to the end.
        let mut groups: Vec<Vec<BarItem>> = vec![vec![]];
        for i in &set.items {
            if *i == BarItem::Space { groups.push(vec![]) } else { groups.last_mut().expect("never empty").push(*i) }
        }
        let screen = monitor.connector().map(|c| c.to_string()).unwrap_or_default();
        let mut guards = Vec::new();
        let mut there = Vec::new();
        let mut fill = |items: &[BarItem]| {
            let b = gtk::Box::new(way, 0);
            for i in items {
                if let Some(w) = item(*i, set, &screen, upright, &window, &mut guards) {
                    w.add_css_class(&format!("it-{}", i.as_str()));
                    b.append(&w);
                    there.push((*i, w));
                }
            }
            b
        };
        match (groups.len(), set.align) {
            (0 | 1, Align::Center) => bar.set_center_widget(Some(&fill(&groups[0]))),
            (0 | 1, Align::Start) => bar.set_start_widget(Some(&fill(&groups[0]))),
            (2, Align::Center) => {
                bar.set_center_widget(Some(&fill(&groups[0])));
                bar.set_end_widget(Some(&fill(&groups[1])));
            }
            (n, _) => {
                bar.set_start_widget(Some(&fill(&groups[0])));
                bar.set_end_widget(Some(&fill(&groups[n - 1])));
                if n > 2 {
                    let middle: Vec<BarItem> = groups[1..n - 1].iter().flatten().copied().collect();
                    bar.set_center_widget(Some(&fill(&middle)));
                }
            }
        }
        menu_for_bar(&bar);
        window.set_child(Some(&bar));
        window.update_property(&[Property::Label(&tr("Taskbar"))]);
        window.present();

        let hider = (set.autohide != Hiding::Never).then(|| Hider::new(&window, set.position, size + margin));
        if let Some(h) = &hider {
            if set.autohide == Hiding::WhenCovered {
                let (h, name) = (h.clone(), screen.clone());
                let update = move |s: &State| {
                    let covered = s.screens.iter().find(|x| x.name == name).is_some_and(|m| {
                        let line = match h_side() {
                            Side::Bottom => (m.x, m.y + m.height - size, m.width, size),
                            Side::Top => (m.x, m.y, m.width, size),
                            Side::Left => (m.x, m.y, size, m.height),
                            Side::Right => (m.x + m.width - size, m.y, size, m.height),
                        };
                        s.windows.iter().any(|w| {
                            w.visible
                                && w.screen == name
                                && w.x < line.0 + line.2
                                && line.0 < w.x + w.width
                                && w.y < line.1 + line.3
                                && line.1 < w.y + w.height
                        })
                    });
                    h.pin(!covered);
                };
                update(&shell().desk.state());
                guards.push(shell().desk.on_state(update));
            } else {
                h.show(false);
            }
        }
        Self { window, _guards: guards, _hider: hider, items: there }
    }
}

fn clicks_at_the_edge(window: &gtk::Window, bar: &gtk::CenterBox) {
    let click = gtk::GestureClick::new();
    let bar = bar.downgrade();
    click.connect_released(move |g, _, x, y| {
        let (Some(bar), Some(w)) = (bar.upgrade(), g.widget()) else { return };
        let Some(b) = bar.compute_bounds(&w) else { return };
        let (left, top, right, bottom) = (f64::from(b.x()), f64::from(b.y()), f64::from(b.x() + b.width()), f64::from(b.y() + b.height()));
        if (left..right).contains(&x) && (top..bottom).contains(&y) {
            return;
        }
        // The nearest button further inside. Between the edge of the bar and its buttons is some space.
        let button = (1..16).map(f64::from).find_map(|inside| {
            let at = (x.clamp(left + inside, right - inside) - left, y.clamp(top + inside, bottom - inside) - top);
            let hit = bar.pick(at.0, at.1, gtk::PickFlags::DEFAULT)?;
            hit.clone().downcast::<gtk::Button>().ok().or_else(|| hit.ancestor(gtk::Button::static_type()).and_downcast())
        });
        if let Some(b) = button {
            b.emit_clicked();
        }
    });
    window.add_controller(click);
}

fn h_side() -> Side {
    shell().live.get::<Taskbar>().position
}

/// A right click on an empty part of the bar.
fn menu_for_bar(bar: &gtk::CenterBox) {
    let click = gtk::GestureClick::builder().button(3).build();
    let b = bar.downgrade();
    click.connect_pressed(move |g, _, x, y| {
        let Some(bar) = b.upgrade() else { return };
        // Buttons have menus of their own.
        if bar
            .pick(x, y, gtk::PickFlags::DEFAULT)
            .is_some_and(|w| w.ancestor(gtk::Button::static_type()).is_some() || w.is::<gtk::Button>())
        {
            return;
        }
        g.set_state(gtk::EventSequenceState::Claimed);
        let items = vec![
            (tr("Customize the taskbar"), Box::new(|| crate::edit::toggle("taskbar")) as Box<dyn Fn()>),
            (tr("Task manager"), Box::new(|| shell().apps.launch("org.iterum.TaskManager"))),
            (tr("Show the desktop"), Box::new(|| shell().desk.do_to("show-desktop", ""))),
        ];
        popup(bar.upcast_ref(), Some((x, y)), items);
    });
    bar.add_controller(click);
}

pub type Choices = Vec<(String, Box<dyn Fn()>)>;

/// A small menu that opens from a widget.
pub fn popup(parent: &gtk::Widget, at: Option<(f64, f64)>, items: Choices) {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let p = gtk::Popover::builder().has_arrow(false).child(&list).build();
    p.set_parent(parent);
    if let Some((x, y)) = at {
        p.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    }
    p.set_position(match h_side() {
        Side::Top => gtk::PositionType::Bottom,
        Side::Left => gtk::PositionType::Right,
        Side::Right => gtk::PositionType::Left,
        Side::Bottom => gtk::PositionType::Top,
    });
    for (name, f) in items {
        if name.is_empty() {
            list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            continue;
        }
        let b = gtk::Button::builder()
            .child(&gtk::Label::builder().label(&name).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(44).build())
            .build();
        b.add_css_class("flat");
        let weak = p.downgrade();
        b.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.popdown();
            }
            f();
        });
        list.append(&b);
    }
    p.connect_closed(|p| {
        let p = p.clone();
        // Not while GTK is still closing it.
        glib::idle_add_local_once(move || p.unparent());
    });
    p.popup();
}

/// One piece of a bar. `None` when this PC has nothing to show for it.
pub fn item(i: BarItem, set: &Taskbar, screen: &str, upright: bool, window: &gtk::Window, guards: &mut Vec<Guard>) -> Option<gtk::Widget> {
    let small = (set.icon_size as i32 * 7 / 10).clamp(14, 22);
    let act = |b: &gtk::Button, action: &'static str| {
        b.connect_clicked(move |_| shell().act(&iterum_ipc::Do { action: action.into(), ..Default::default() }));
    };
    Some(match i {
        BarItem::Start => {
            let b = button(&tr("Start"), &logo(if set.icon_size > 34 { 28 } else { 24 }));
            b.add_css_class("start");
            panel::light(&b, "start");
            act(&b, "start-menu");
            let click = gtk::GestureClick::builder().button(3).build();
            click.connect_pressed(|_, _, _, _| shell().act(&iterum_ipc::Do { action: "system-menu".into(), ..Default::default() }));
            b.add_controller(click);
            b.upcast()
        }
        BarItem::Search => {
            let b = button(&tr("Search"), &icon("system-search-symbolic", small));
            panel::light(&b, "search");
            act(&b, "search");
            b.upcast()
        }
        BarItem::Overview => {
            let b = button(&tr("All windows and desktops"), &icon("view-grid-symbolic", small));
            act(&b, "overview");
            b.upcast()
        }
        BarItem::Layout => layout(small, screen, guards),
        BarItem::Notifications => {
            let badge = gtk::Label::builder().halign(gtk::Align::End).valign(gtk::Align::Start).visible(false).build();
            badge.add_css_class("badge");
            let image = icon("notification-symbolic", small);
            let over = gtk::Overlay::builder().child(&image).build();
            over.add_overlay(&badge);
            let b = button(&tr("Notifications"), &over);
            panel::light(&b, "center");
            act(&b, "notification-center");
            let weak = b.downgrade();
            shell().notes.follow(move |count, quiet| {
                let Some(b) = weak.upgrade() else { return false };
                badge.set_label(&count.to_string());
                badge.set_visible(count > 0);
                image.set_icon_name(Some(if quiet { "notification-disabled-symbolic" } else { "notification-symbolic" }));
                b.update_property(&[Property::Label(&format!("{}: {count}", tr("Notifications")))]);
                true
            });
            b.upcast()
        }
        BarItem::ShowDesktop => {
            let b = button(&tr("Show the desktop"), &gtk::Box::new(gtk::Orientation::Horizontal, 0));
            b.add_css_class("corner");
            b.connect_clicked(|_| shell().desk.do_to("show-desktop", ""));
            b.upcast()
        }
        BarItem::Clock => clock(&set.clock, &set.date, upright, !set.items.contains(&BarItem::Notifications)),
        BarItem::Status => {
            let both = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
            both.append(&crate::addons::signs(upright));
            both.append(&crate::record::sign());
            both.append(&crate::remote::sign());
            both.append(&crate::using::camera());
            both.append(&crate::using::microphone());
            both.append(&status(if upright { small } else { small.min(18) }, upright));
            both.upcast()
        }
        BarItem::Controls => {
            let b = button(&tr("Control centre"), &icon("view-list-symbolic", small));
            panel::light(&b, "quick");
            b.connect_clicked(|_| shell().quick.toggle());
            let both = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
            both.append(&crate::addons::signs(upright));
            both.append(&crate::record::sign());
            both.append(&crate::remote::sign());
            both.append(&crate::using::camera());
            both.append(&crate::using::microphone());
            both.append(&b);
            both.upcast()
        }
        BarItem::Keyboard => keyboard(guards),
        BarItem::Desktops => desktops(screen, upright, guards),
        BarItem::Title => title(guards),
        BarItem::Monitor => monitor(),
        BarItem::Tray => shell().tray.widget(small, upright),
        BarItem::Apps => tasks(set, screen, upright, window, guards),
        BarItem::Weather => weather(small, upright),
        BarItem::Space => return None,
    })
}

/// How it is outside. Takes no room until there is a place and an answer.
fn weather(size: i32, upright: bool) -> gtk::Widget {
    let line = gtk::Box::builder().spacing(11).build();
    let image = gtk::Image::builder().pixel_size(size.max(24)).build();
    let words = gtk::Label::builder().xalign(0.0).visible(!upright).build();
    words.add_css_class("clock");
    line.append(&image);
    line.append(&words);
    let b = button(&tr("Weather"), &line);
    b.connect_clicked(|_| shell().open_settings("weather"));
    let weak = b.downgrade();
    shell().sky.follow(move |w, fahrenheit| {
        let Some(b) = weak.upgrade() else { return false };
        b.set_visible(w.is_some());
        if let Some(w) = w {
            image.set_icon_name(Some(w.now.icon(w.day)));
            let safe = |t: &str| glib::markup_escape_text(t).to_string();
            let (degrees, sky) = (w.degrees(fahrenheit), tr(w.words()));
            words.set_markup(&format!("<b>{}</b>\n<span size='82%' alpha='78%'>{}</span>", safe(&degrees), safe(&sky)));
            // Naming the source is the condition for using it (CC BY 4.0).
            b.set_tooltip_text(Some(&format!("{}: {degrees}, {}\n{}", w.place, tr(w.now.words()), tr("Weather data by Open-Meteo.com"))));
            b.update_property(&[Property::Label(&format!("{}, {}: {degrees}, {sky}", tr("Weather"), w.place))]);
        }
        true
    });
    b.upcast()
}

fn time(format: &str) -> String {
    glib::DateTime::now_local().and_then(|t| t.format(format)).map(Into::into).unwrap_or_default()
}

/// Says the name of a button again after something in it changed.
type Rename = Box<dyn Fn()>;

/// `news` puts a dot on it while there are notifications, for a bar without a bell.
pub fn clock(format: &str, date: &str, upright: bool, news: bool) -> gtk::Widget {
    let lines = gtk::Label::builder().justify(if upright { gtk::Justification::Center } else { gtk::Justification::Right }).build();
    lines.add_css_class("clock");
    let over = gtk::Overlay::builder().child(&lines).build();
    let b = button(&tr("Time and calendar"), &over);
    panel::light(&b, "center");
    let waiting: Rc<RefCell<String>> = Rc::default();
    let name: Rc<RefCell<Option<Rename>>> = Rc::default();
    let say = name.clone();
    if news {
        let dot = gtk::Box::builder().halign(gtk::Align::End).valign(gtk::Align::Start).visible(false).build();
        dot.add_css_class("news");
        over.add_overlay(&dot);
        let (weak, waiting) = (dot.downgrade(), waiting.clone());
        shell().notes.follow(move |count, _| {
            let Some(d) = weak.upgrade() else { return false };
            d.set_visible(count > 0);
            *waiting.borrow_mut() = if count > 0 {
                format!(", {}", iterum_ui::tr_n("{} notification", "{} notifications", u32::try_from(count).unwrap_or(u32::MAX)))
            } else {
                String::new()
            };
            // Screen readers hear it now, and not when the minute changes.
            if let Some(f) = &*say.borrow() {
                f();
            }
            true
        });
    }
    b.connect_clicked(|_| shell().notes.toggle_center());
    // An upright bar is too narrow for a date.
    let text = if date.is_empty() || upright { format.to_string() } else { format!("{format}\n{date}") };
    let (weak, shown) = (b.downgrade(), lines.downgrade());
    *name.borrow_mut() = Some(Box::new(move || {
        let (Some(b), Some(l)) = (weak.upgrade(), shown.upgrade()) else { return };
        let now = l.text().replace('\n', if upright { ":" } else { ", " });
        b.update_property(&[Property::Label(&format!("{now}{}, {}", waiting.borrow(), tr("open the calendar")))]);
    }));
    let weak = b.downgrade();
    let update = move || {
        let Some(b) = weak.upgrade() else { return false };
        let now = time(&text);
        if lines.label() != now {
            lines.set_label(&now);
            if let Some((hour, day)) = now.split_once('\n').filter(|_| !upright) {
                let safe = |t: &str| glib::markup_escape_text(t).to_string();
                lines.set_markup(&format!("<b>{}</b>\n<span size='82%' alpha='78%'>{}</span>", safe(hour), safe(day)));
            }
            if let Some(f) = &*name.borrow() {
                f();
            }
            b.set_tooltip_text(Some(&time("%A, %d %B %Y")));
        }
        true
    };
    update();
    // Wakes up right after the minute changes, or each second if seconds are shown.
    fn next(f: impl Fn() -> bool + 'static, seconds: bool) {
        let now = glib::DateTime::now_local().map_or(0.0, |t| t.seconds());
        let wait = if seconds { 1.0 - now.fract() } else { 60.0 - now };
        glib::timeout_add_local_once(std::time::Duration::from_secs_f64(wait.max(0.05) + 0.01), move || {
            if f() {
                next(f, seconds);
            }
        });
    }
    next(update, format.contains("%S") || format.contains("%T"));
    b.upcast()
}

pub fn status(size: i32, upright: bool) -> gtk::Widget {
    let row = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 7);
    let (net, vol, bat) =
        (icon("network-offline-symbolic", size), icon("audio-volume-high-symbolic", size), icon("battery-symbolic", size));
    row.append(&net);
    row.append(&vol);
    row.append(&bat);
    let b = button(&tr("Network, sound and battery"), &row);
    b.connect_clicked(|_| shell().quick.toggle());
    panel::light(&b, "quick");
    // Turning the wheel here changes the volume, as many people try.
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE);
    wheel.connect_scroll(|_, _, dy| {
        let s = shell();
        s.status.change_volume(if dy < 0.0 { 5 } else { -5 });
        glib::Propagation::Stop
    });
    b.add_controller(wheel);
    let weak = b.downgrade();
    shell().status.follow(move |n| {
        let Some(b) = weak.upgrade() else { return false };
        net.set_icon_name(Some(n.network_icon()));
        vol.set_icon_name(Some(n.volume_icon()));
        bat.set_visible(n.battery.is_some());
        bat.set_icon_name(n.battery_icon().as_deref());
        let mut words =
            vec![crate::quick::network_words(n), if n.muted { tr("Sound off") } else { format!("{} {} %", tr("Volume"), n.volume) }];
        if let Some(x) = &n.battery {
            words.push(format!("{} {} %", tr("Battery"), x.percent));
        }
        b.set_tooltip_text(Some(&words.join("\n")));
        b.update_property(&[Property::Label(&words.join(", "))]);
        true
    });
    b.upcast()
}

fn keyboard(guards: &mut Vec<Guard>) -> gtk::Widget {
    let l = gtk::Label::new(None);
    let b = button(&tr("Keyboard layout"), &l);
    b.connect_clicked(|_| shell().desk.do_to("keyboard-layout", "next"));
    let shown = b.clone();
    let update = move |s: &State| {
        shown.set_visible(s.keyboard_layouts.len() > 1);
        let name = s.keyboard_layouts.get(s.keyboard_layout).map(|n| n.to_uppercase()).unwrap_or_default();
        l.set_label(&name);
        shown.update_property(&[Property::Label(&format!("{}: {name}", tr("Keyboard layout")))]);
    };
    update(&shell().desk.state());
    guards.push(shell().desk.on_state(update));
    b.upcast()
}

fn desktops(screen: &str, upright: bool, guards: &mut Vec<Guard>) -> gtk::Widget {
    let row = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
    row.add_css_class("desktops");
    let (out, screen) = (row.clone(), screen.to_string());
    let shown: RefCell<Vec<(u32, String, bool, bool)>> = RefCell::default();
    let kept: Kept<gtk::Label> = Kept::default();
    let update = move |s: &State| {
        let now: Vec<_> = s.desktops.iter().map(|d| (d.number, d.name.clone(), d.shown_on.contains(&screen), d.windows > 0)).collect();
        if *shown.borrow() == now {
            return;
        }
        let keys: Vec<String> = now.iter().map(|d| d.0.to_string()).collect();
        let make = |i: usize| {
            let l = gtk::Label::new(None);
            let b = button("", &l);
            let n = keys[i].clone();
            b.connect_clicked(move |_| shell().desk.do_to("desktop", &n));
            (b.upcast(), l)
        };
        kept.show(&row, &keys, make, |i, b, l| {
            let (n, name, here, full) = &now[i];
            let label = if name.is_empty() { n.to_string() } else { name.clone() };
            l.set_label(&label);
            b.update_property(&[Property::Label(&format!("{} {label}", tr("Desktop")))]);
            mark(b, "here", *here);
            mark(b, "full", *full);
        });
        *shown.borrow_mut() = now;
    };
    update(&shell().desk.state());
    guards.push(shell().desk.on_state(update));
    out.upcast()
}

/// Lets the windows of the current desktop arrange themselves, or lie free.
fn layout(size: i32, screen: &str, guards: &mut Vec<Guard>) -> gtk::Widget {
    let b = button(&tr("Arrange windows by themselves"), &icon("view-dual-symbolic", size));
    b.connect_clicked(|b| shell().desk.do_to("layout", if b.has_css_class("on") { "floating" } else { "dwindle" }));
    let (shown, screen) = (b.clone(), screen.to_string());
    let update = move |s: &State| {
        let on = s.desktops.iter().any(|d| d.shown_on.contains(&screen) && d.layout != "floating");
        mark(&shown, "on", on);
        shown.set_tooltip_text(Some(&if on { tr("Let windows lie free") } else { tr("Arrange windows by themselves") }));
        shown.update_state(&[gtk::accessible::State::Pressed(if on {
            gtk::AccessibleTristate::True
        } else {
            gtk::AccessibleTristate::False
        })]);
    };
    update(&shell().desk.state());
    guards.push(shell().desk.on_state(update));
    b.upcast()
}

fn title(guards: &mut Vec<Guard>) -> gtk::Widget {
    let l = gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).max_width_chars(60).margin_start(8).margin_end(8).build();
    let out = l.clone();
    let update = move |s: &State| {
        let w = s.windows.iter().find(|w| Some(w.id) == s.focused);
        l.set_label(&w.map_or(String::new(), |w| if w.title.is_empty() { shell().apps.name(&w.app) } else { w.title.clone() }));
    };
    update(&shell().desk.state());
    guards.push(shell().desk.on_state(update));
    out.upcast()
}

/// Processor and memory use, read from the kernel.
fn monitor() -> gtk::Widget {
    let l = gtk::Label::new(None);
    l.add_css_class("clock");
    let b = button(&tr("Processor and memory"), &l);
    b.connect_clicked(|_| shell().apps.launch("org.iterum.TaskManager"));
    let last = std::cell::Cell::new((0u64, 0u64));
    let weak = b.downgrade();
    let update = move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let cpu = std::fs::read_to_string("/proc/stat").unwrap_or_default();
        let n: Vec<u64> = cpu.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
        let (idle, total) = (n.get(3).unwrap_or(&0) + n.get(4).unwrap_or(&0), n.iter().take(8).sum::<u64>());
        let (old_idle, old_total) = last.replace((idle, total));
        let busy = 100.0 - 100.0 * (idle - old_idle) as f64 / (total - old_total).max(1) as f64;
        let mem = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let kb =
            |k: &str| mem.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok()).unwrap_or(1.0);
        let used = 100.0 * (1.0 - kb("MemAvailable:") / kb("MemTotal:"));
        l.set_label(&format!("{busy:.0}% · {used:.0}%"));
        glib::ControlFlow::Continue
    };
    update();
    glib::timeout_add_seconds_local(2, update);
    b.upcast()
}

// -- programs

struct Task {
    id: String,
    windows: Vec<Window>,
}

fn grouped(set: &Taskbar, s: &State) -> Vec<Task> {
    let apps = &shell().apps;
    let mut out: Vec<Task> =
        set.pins.iter().filter(|p| shell().apps.find(p).is_some()).map(|p| Task { id: p.clone(), windows: vec![] }).collect();
    let mut windows: Vec<&Window> = s.windows.iter().filter(|w| w.hidden_desktop.is_none()).collect();
    // By age, so buttons don't move when the focus changes.
    windows.sort_by_key(|w| w.id);
    for w in windows {
        let hit = out.iter_mut().find(|t| apps.same(&t.id, &w.app) && (set.group == Grouping::Always || t.windows.is_empty()));
        match hit {
            Some(t) => t.windows.push(w.clone()),
            None => out.push(Task { id: apps.id_of(&w.app), windows: vec![w.clone()] }),
        }
    }
    out
}

fn tasks(set: &Taskbar, screen: &str, upright: bool, window: &gtk::Window, guards: &mut Vec<Guard>) -> gtk::Widget {
    let row = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
    row.update_property(&[Property::Label(&tr("Programs"))]);
    row.add_css_class("programs");
    let out = row.clone();
    let (set, screen, window) = (set.clone(), screen.to_string(), window.clone());
    type Look = Vec<(String, Vec<(u64, String, bool, bool)>, bool)>;
    let shown: RefCell<Look> = RefCell::default();
    let kept: Kept<TaskParts> = Kept::default();
    let update = move |s: &State| {
        let list = grouped(&set, s);
        let look: Look = list
            .iter()
            .map(|t| {
                let active = t.windows.iter().any(|w| s.focused == Some(w.id) && w.visible);
                (
                    t.id.clone(),
                    t.windows
                        .iter()
                        .map(|w| {
                            (w.id, if set.labels || t.windows.len() > 1 { w.title.clone() } else { String::new() }, w.minimized, w.urgent)
                        })
                        .collect(),
                    active,
                )
            })
            .collect();
        if *shown.borrow() == look {
            return;
        }
        *shown.borrow_mut() = look;
        let mut seen: Vec<&str> = vec![];
        let keys: Vec<String> = list
            .iter()
            .map(|t| {
                let again = seen.contains(&t.id.as_str());
                seen.push(&t.id);
                if again { format!("{} {}", t.id, t.windows.first().map_or(0, |w| w.id)) } else { t.id.clone() }
            })
            .collect();
        kept.show(&row, &keys, |i| task(&list[i].id, &set, upright), |i, b, v| v.show(b, &list[i], &set, s));
        tell_places(&row, &window, &screen, &set);
    };
    update(&shell().desk.state());
    guards.push(shell().desk.on_state(update));
    out.upcast()
}

/// What changes on a program's button while it stays.
#[derive(Clone)]
struct TaskParts {
    title: Option<gtk::Label>,
    mark: gtk::Box,
    windows: Rc<RefCell<Vec<Window>>>,
}

impl TaskParts {
    fn show(&self, b: &gtk::Widget, t: &Task, set: &Taskbar, s: &State) {
        let name = shell().apps.name(&t.id);
        if let Some(l) = &self.title {
            let title = t.windows.first().map(|w| if w.title.is_empty() { &name } else { &w.title });
            l.set_visible(title.is_some());
            l.set_label(title.map_or("", |t| t));
        }
        let words = match t.windows.as_slice() {
            [] => name,
            [w] => format!("{name}: {}", w.title),
            many => format!("{name}, {} {}", many.len(), tr("windows")),
        };
        b.update_property(&[Property::Label(&words)]);
        b.set_tooltip_text((t.windows.is_empty() || !set.previews).then_some(words.as_str()));
        let active = t.windows.iter().any(|w| s.focused == Some(w.id) && w.visible);
        mark(&self.mark, "running", !t.windows.is_empty());
        mark(&self.mark, "active", active);
        mark(b, "active", active);
        mark(b, "urgent", t.windows.iter().any(|w| w.urgent));
        self.windows.replace(t.windows.clone());
    }
}

fn task(id: &str, set: &Taskbar, upright: bool) -> (gtk::Widget, TaskParts) {
    let image = gtk::Image::builder().gicon(&shell().apps.icon(id)).pixel_size(set.icon_size as i32).build();
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.set_halign(gtk::Align::Center);
    line.append(&image);
    let title = (set.labels && !upright)
        .then(|| gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).width_chars(14).max_width_chars(18).xalign(0.0).build());
    if let Some(l) = &title {
        line.append(l);
    }
    // What runs gets a sign on the side of the bar that is at the edge of the screen.
    let (across, up) = match h_side() {
        Side::Left => (gtk::Align::Start, gtk::Align::Center),
        Side::Right => (gtk::Align::End, gtk::Align::Center),
        _ => (gtk::Align::Center, gtk::Align::End),
    };
    let mark = gtk::Box::builder().halign(across).valign(up).build();
    mark.add_css_class("mark");
    let over = gtk::Overlay::builder().child(&line).build();
    over.add_overlay(&mark);
    let b = button("", &over);
    b.add_css_class("task");
    program_class(&b, id);
    b.set_widget_name(id);
    let windows: Rc<RefCell<Vec<Window>>> = Rc::default();
    let (name, now) = (id.to_string(), windows.clone());
    let one_window = set.group == Grouping::Never;
    b.connect_clicked(move |b| {
        let list = now.borrow().clone();
        match list.as_slice() {
            [w] if one_window => {
                let s = shell();
                let on = s.desk.fresh().focused == Some(w.id);
                s.desk.do_on(if on { "minimize" } else { "focus" }, w.id);
            }
            [] | [_] => shell().click_app(&name),
            _ => previews(b, list),
        }
    });
    let (name, now) = (id.to_string(), windows.clone());
    // The middle button opens another window.
    let click = gtk::GestureClick::builder().button(0).build();
    click.connect_pressed(move |g, _, _, _| {
        let Some(w) = g.widget() else { return };
        match g.current_button() {
            2 => shell().apps.launch(&name),
            3 => task_menu(&w, &name, &now.borrow().clone()),
            _ => return,
        }
        g.set_state(gtk::EventSequenceState::Claimed);
    });
    b.add_controller(click);
    if set.previews {
        hover(&b, windows.clone());
    }
    (b.upcast(), TaskParts { title, mark, windows })
}

/// Shows previews after the pointer has rested on a button.
fn hover(b: &gtk::Button, windows: Rc<RefCell<Vec<Window>>>) {
    let motion = gtk::EventControllerMotion::new();
    let wait: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let (w1, weak) = (wait.clone(), b.downgrade());
    motion.connect_enter(move |_, _, _| {
        let (weak, windows, w) = (weak.clone(), windows.clone(), w1.clone());
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(450), move || {
            w.borrow_mut().take();
            if let Some(b) = weak.upgrade().filter(|b| b.is_mapped() && b.state_flags().contains(gtk::StateFlags::PRELIGHT)) {
                let list = windows.borrow().clone();
                if !list.is_empty() {
                    previews(&b, list);
                }
            }
        });
        if let Some(old) = w1.borrow_mut().replace(id) {
            old.remove();
        }
    });
    motion.connect_leave(move |_| {
        if let Some(id) = wait.borrow_mut().take() {
            id.remove();
        }
    });
    b.add_controller(motion);
}

thread_local! {
    static OPEN: RefCell<glib::WeakRef<gtk::Popover>> = RefCell::default();
}

/// Pictures of a program's windows, to choose or close one.
fn previews(b: &gtk::Button, windows: Vec<Window>) {
    if let Some(p) = OPEN.with(|o| o.borrow().upgrade()) {
        let same = p.parent().as_ref() == Some(b.upcast_ref());
        p.popdown();
        if same {
            return;
        }
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let p = gtk::Popover::builder().has_arrow(false).autohide(false).child(&row).build();
    p.set_parent(b);
    p.set_position(match h_side() {
        Side::Top => gtk::PositionType::Bottom,
        Side::Left => gtk::PositionType::Right,
        Side::Right => gtk::PositionType::Left,
        Side::Bottom => gtk::PositionType::Top,
    });
    for w in windows {
        let one = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.append(
            &gtk::Label::builder()
                .label(&w.title)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .max_width_chars(22)
                .build(),
        );
        let close = iterum_ui::controls::icon_button("window-close-symbolic", &format!("{} {}", tr("Close"), w.title));
        let (weak, id) = (p.downgrade(), w.id);
        close.connect_clicked(move |_| {
            shell().desk.do_on("close", id);
            if let Some(p) = weak.upgrade() {
                p.popdown();
            }
        });
        head.append(&close);
        one.append(&head);
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).width_request(210).height_request(130).build();
        picture.set_paintable(shell().desk.picture(Target::Window(w.id), 420, 260).as_ref());
        one.append(&picture);
        let choose = gtk::Button::builder().child(&one).build();
        choose.add_css_class("flat");
        choose.update_property(&[Property::Label(&w.title)]);
        let weak = p.downgrade();
        choose.connect_clicked(move |_| {
            shell().desk.do_on("focus", id);
            if let Some(p) = weak.upgrade() {
                p.popdown();
            }
        });
        row.append(&choose);
    }
    // Closes when the pointer leaves both the button and the pictures.
    let leave = {
        let (p, b) = (p.downgrade(), b.downgrade());
        move || {
            let (p, b) = (p.clone(), b.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(280), move || {
                let over = |w: &gtk::Widget| w.state_flags().contains(gtk::StateFlags::PRELIGHT);
                if let (Some(p), Some(b)) = (p.upgrade(), b.upgrade())
                    && !over(p.upcast_ref())
                    && !over(b.upcast_ref())
                {
                    p.popdown();
                }
            });
        }
    };
    for w in [p.upcast_ref::<gtk::Widget>(), b.upcast_ref()] {
        let m = gtk::EventControllerMotion::new();
        let leave = leave.clone();
        m.connect_leave(move |_| leave());
        w.add_controller(m);
    }
    p.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || {
            if p.parent().is_some() {
                p.unparent();
            }
        });
    });
    OPEN.with(|o| o.borrow().set(Some(&p)));
    p.popup();
}

/// The menu of a program's button, in the taskbar and the Dock.
pub fn task_menu(w: &gtk::Widget, id: &str, windows: &[Window]) {
    // The previews would lie under the menu and catch the pointer.
    if let Some(p) = OPEN.with(|o| o.borrow().upgrade()) {
        p.popdown();
    }
    let s = shell();
    let mut items: Choices = Vec::new();
    if let Some(app) = s.apps.find(id) {
        for a in app.list_actions() {
            let (app, a) = (app.clone(), a.to_string());
            items.push((app.action_name(&a).into(), Box::new(move || app.launch_action(&a, gio::AppLaunchContext::NONE))));
        }
        if !items.is_empty() {
            items.push((String::new(), Box::new(|| {})));
        }
        let name = id.to_string();
        items.push((s.apps.name(id), Box::new(move || shell().apps.launch(&name))));
    }
    let taskbar = s.live.get::<Taskbar>();
    let (part, pins) = if taskbar.enabled { ("taskbar", taskbar.pins) } else { ("dock", s.live.get::<iterum_components::Dock>().pins) };
    let pinned = pins.iter().position(|p| s.apps.same(p, id));
    let name = s.apps.id_of(id);
    items.push((
        if pinned.is_some() { tr("Unpin") } else { tr("Pin") },
        Box::new(move || {
            let mut pins = pins.clone();
            match pinned {
                Some(i) => drop(pins.remove(i)),
                None => pins.push(name.clone()),
            }
            if let Err(e) = shell().live.set(part, "pin", Some(iterum_schema::Value::List(pins))) {
                eprintln!("{e}");
            }
        }),
    ));
    if !windows.is_empty() {
        let ids: Vec<u64> = windows.iter().map(|w| w.id).collect();
        let text = if ids.len() == 1 { tr("Close the window") } else { tr("Close all windows") };
        items.push((
            text,
            Box::new(move || {
                for i in &ids {
                    shell().desk.do_on("close", *i);
                }
            }),
        ));
    }
    popup(w, None, items);
}

/// Tells the compositor where each button is, for the minimize animation.
pub fn tell_places(row: &gtk::Box, window: &gtk::Window, screen: &str, _: &Taskbar) {
    let (row, window, screen) = (row.downgrade(), window.downgrade(), screen.to_string());
    glib::timeout_add_local_once(std::time::Duration::from_millis(120), move || {
        let (Some(row), Some(window)) = (row.upgrade(), window.upgrade()) else { return };
        let s = shell();
        // The bar's own place, from the compositor.
        let Some(iterum_ipc::Reply::Panels(panels)) = s.desk.ask(&Request::Panels) else { return };
        let name = window.namespace().unwrap_or_default();
        let Some(p) = panels.iter().find(|p| p.name == name && p.screen == screen) else { return };
        let mut child = row.first_child();
        while let Some(c) = child {
            let id = c.widget_name();
            if let Some(b) = c.compute_bounds(&window).filter(|_| !id.is_empty()) {
                let (x, y) = (p.x + b.x() as i32, p.y + b.y() as i32);
                let apps: Vec<String> = s
                    .desk
                    .state()
                    .windows
                    .iter()
                    .filter(|w| s.apps.same(&w.app, &id))
                    .map(|w| w.app.clone())
                    .chain([id.to_string()])
                    .collect();
                for app in apps {
                    s.desk.ask(&Request::Icon { app, screen: screen.clone(), x, y, width: b.width() as i32, height: b.height() as i32 });
                }
            }
            child = c.next_sibling();
        }
    });
}
