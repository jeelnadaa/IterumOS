// SPDX-License-Identifier: GPL-3.0-or-later
//! Pages about the PC itself: network, battery, security, and what it is.
//! They show what is really so, by asking the programs that are in charge of it.

use std::cell::Cell;
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_system::load::{Sample, size};
use iterum_ui::controls::{fact, named_button};
use iterum_ui::{Live, tr};

use crate::look::card;

/// What a program prints, or nothing when it isn't there or fails.
fn ask(line: &[&str]) -> Option<String> {
    let out = Command::new(line[0]).args(&line[1..]).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Text at the end of a row.
pub fn says(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).valign(gtk::Align::Center).halign(gtk::Align::End).build();
    l.add_css_class("muted");
    l
}

/// A card that is filled as soon as `read` is done beside the main work.
fn later<T: Send + 'static>(read: impl FnOnce() -> T + Send + 'static, show: impl FnOnce(&gtk::Box, T) + 'static) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let to = b.clone();
    glib::spawn_future_local(async move {
        if let Ok(v) = gio::spawn_blocking(read).await {
            show(&to, v);
        }
    });
    b.upcast()
}

/// Runs something that changes the PC, and says when it didn't work.
pub fn act(from: &impl IsA<gtk::Widget>, line: Vec<String>, done: impl FnOnce(bool) + 'static) {
    let window = from.root().and_downcast::<gtk::Window>();
    glib::spawn_future_local(async move {
        let r = gio::spawn_blocking(move || Command::new(&line[0]).args(&line[1..]).stdin(Stdio::null()).output()).await;
        // Of pkexec: the user closed the question for the password. That is no error.
        if matches!(&r, Ok(Ok(o)) if o.status.code() == Some(126)) {
            done(false);
            return;
        }
        let error = match r {
            Ok(Ok(o)) if o.status.success() => None,
            Ok(Ok(o)) => Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
            Ok(Err(e)) => Some(e.to_string()),
            Err(_) => Some(String::new()),
        };
        done(error.is_none());
        if let Some(e) = error {
            gtk::AlertDialog::builder().modal(true).message(tr("This couldn't be changed")).detail(tr(&e)).build().show(window.as_ref());
        }
    });
}

/// A switch that only stays where it was put when the change worked.
fn switch(name: &str, on: bool, line: impl Fn(bool) -> Vec<String> + 'static) -> gtk::Switch {
    let s = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
    s.update_property(&[Property::Label(name)]);
    s.connect_state_set(move |s, on| {
        let w = s.downgrade();
        act(s, line(on), move |fine| {
            if let Some(s) = w.upgrade() {
                if fine {
                    s.set_state(on);
                } else {
                    s.set_active(s.state());
                }
            }
        });
        glib::Propagation::Stop
    });
    s
}

pub fn words(l: &[&str]) -> Vec<String> {
    l.iter().map(ToString::to_string).collect()
}

// -- drivers

/// What is built in and which driver it uses. The same as `iter drivers`.
pub fn drivers() -> gtk::Widget {
    use iter::drivers::{Advice, Kind, all};
    let read = || {
        let all = all(&iter::system::Root::to_read());
        // After installing, the old one still runs until the next start.
        let there = Path::new("/usr/lib/modprobe.d/nvidia-utils.conf").exists();
        (all, there)
    };
    later(read, |to, (all, there)| {
        let row = |d: &iter::drivers::Device| {
            let kind = match d.kind {
                Kind::Graphics => tr("Graphics"),
                Kind::Network => tr("Network"),
                Kind::Sound => tr("Sound"),
            };
            let help = match d.advice {
                Advice::Fine => kind,
                Advice::Better | Advice::Older if there => format!("{kind} · {}", tr("The new driver is used after the next start")),
                Advice::Better => format!("{kind} · {}", tr("NVIDIA's own driver is faster, and games need it. It is about 350 MB.")),
                Advice::Older => {
                    format!(
                        "{kind} · {}",
                        tr(
                            "NVIDIA's last driver for this card is faster, and games need it. It is built on this PC, which takes some minutes and about 1 GB."
                        )
                    )
                }
                Advice::Old => format!("{kind} · {}", tr("NVIDIA doesn't make drivers for this card any more. This is the best there is.")),
                Advice::Missing => format!("{kind} · {}", tr("Nothing drives it. An update may help.")),
            };
            if matches!(d.advice, Advice::Better | Advice::Older) && !there {
                let b = named_button(&tr("Install"), &format!("{}: {}", tr("Install the driver"), d.name));
                b.connect_clicked(|b| {
                    b.set_sensitive(false);
                    b.set_child(Some(&gtk::Label::new(Some(&tr("Installing…")))));
                    let b2 = b.clone();
                    act(b, words(&["pkexec", "/usr/bin/iter", "drivers", "install", "--yes"]), move |fine| {
                        b2.set_sensitive(!fine);
                        b2.set_child(Some(&gtk::Label::new(Some(&if fine { tr("Restart to use it") } else { tr("Install") }))));
                    });
                });
                return fact(&d.name, &help, &b);
            }
            fact(&d.name, &help, &says(&if d.driver.is_empty() { tr("No driver") } else { d.driver.clone() }))
        };
        to.append(&card(all.iter().map(row)));
        if there {
            let b = named_button(&tr("Go back"), &tr("Back to the driver that came with the system"));
            b.connect_clicked(|b| act(b, words(&["pkexec", "/usr/bin/iter", "drivers", "remove", "--yes"]), |_| {}));
            to.append(&card([fact(
                &tr("NVIDIA's own driver is installed"),
                &tr("If something doesn't work with it, use the one that came with the system"),
                &b,
            )]));
        }
    })
}

/// New firmware, where the maker of the PC takes part. Asking takes a while, so it only happens on a click.
pub fn firmware() -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let look = named_button(&tr("Look"), &tr("Look for new firmware"));
    let help = tr("The program that is built into the PC itself. Some makers offer newer versions.");
    b.append(&card([fact(&tr("Firmware"), &help, &look)]));
    let to = b.downgrade();
    look.connect_clicked(move |look| {
        look.set_sensitive(false);
        let (look, to) = (look.clone(), to.clone());
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(iter::firmware::check).await.unwrap_or_else(|_| Err(String::new()));
            look.set_sensitive(true);
            let Some(to) = to.upgrade() else { return };
            while let Some(c) = to.last_child().filter(|c| Some(c) != to.first_child().as_ref()) {
                to.remove(&c);
            }
            let rows: Vec<gtk::ListBoxRow> = match r {
                Err(e) => vec![fact(&tr("Nothing could be found out"), &tr(&e), &gtk::Label::new(None))],
                Ok(all) if all.is_empty() => vec![fact(&tr("There is no newer firmware for this PC"), "", &gtk::Label::new(None))],
                Ok(all) => {
                    let mut rows: Vec<_> =
                        all.iter().map(|n| fact(&n.device, &n.about, &says(&format!("{} → {}", n.now, n.new)))).collect();
                    let go = named_button(&tr("Install"), &tr("Install the new firmware"));
                    go.connect_clicked(|b| act(b, words(&["pkexec", "/usr/bin/iter", "firmware", "update", "--yes"]), |_| {}));
                    rows.push(fact(
                        &tr("Install them"),
                        &tr("Part of it happens when the PC starts the next time. Keep it plugged in."),
                        &go,
                    ));
                    rows
                }
            };
            to.append(&card(rows));
        });
    });
    b.upcast()
}

// -- standard programs

/// Which program opens what. The same as `iterumctl standard`.
pub fn standard() -> gtk::Widget {
    use iterum_system::standard::{KINDS, Places, choose, read};
    let every = || {
        let places = Places::default();
        KINDS.map(|k| (k, read(&places, k)))
    };
    later(every, |b, all| {
        let rows = all.into_iter().filter(|(_, c)| !c.all.is_empty()).map(|(kind, c)| {
            let names: Vec<&str> = c.all.iter().map(|p| p.name.as_str()).collect();
            let d = gtk::DropDown::from_strings(&names);
            d.set_valign(gtk::Align::Center);
            iterum_ui::controls::name_list(&d, &tr(kind.name));
            d.set_selected(c.all.iter().position(|p| Some(p) == c.now.as_ref()).unwrap_or(0) as u32);
            d.connect_selected_notify(move |d| {
                let Some(p) = c.all.get(d.selected() as usize) else { return };
                if let Err(e) = choose(&Places::default(), kind, &p.id) {
                    let w = d.root().and_downcast::<gtk::Window>();
                    gtk::AlertDialog::builder().modal(true).message(tr("This couldn't be changed")).detail(tr(&e)).build().show(w.as_ref());
                }
            });
            fact(&tr(kind.name), "", &d)
        });
        let title = gtk::Label::builder().label(tr("Standard programs")).xalign(0.0).build();
        title.add_css_class("heading");
        b.append(&title);
        b.append(&card(rows));
    })
}

// -- time and language

/// A list with a search box, for the hundreds of time zones and languages.
fn long_list(name: &str, words: &[&str], now: Option<usize>) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(words);
    d.set_valign(gtk::Align::Center);
    d.set_enable_search(true);
    d.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    d.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    d.set_selected(now.map_or(gtk::INVALID_LIST_POSITION, |n| n as u32));
    iterum_ui::controls::name_list(&d, name);
    d
}

/// Runs a command for what is chosen, and goes back to the choice before when it didn't work.
fn on_choice(d: &gtk::DropDown, line: impl Fn(usize) -> Option<Vec<String>> + 'static) {
    let (last, back) = (Rc::new(Cell::new(d.selected())), Rc::new(Cell::new(false)));
    d.connect_selected_notify(move |d| {
        if back.take() {
            return;
        }
        let now = d.selected();
        let Some(line) = line(now as usize) else { return };
        let (d2, last, back) = (d.downgrade(), last.clone(), back.clone());
        act(d, line, move |fine| {
            if fine {
                last.set(now);
            } else if let Some(d) = d2.upgrade().filter(|d| d.selected() != last.get()) {
                back.set(true);
                d.set_selected(last.get());
            }
        });
    });
}

pub fn time() -> gtk::Widget {
    let read = || {
        let get = |what: &str| ask(&["timedatectl", "show", "--value", "--property", what]).unwrap_or_default();
        let zones: Vec<String> = ask(&["timedatectl", "list-timezones"]).unwrap_or_default().lines().map(String::from).collect();
        (zones, get("Timezone"), get("NTP") == "yes")
    };
    later(read, |to, (zones, zone, automatic)| {
        if zones.is_empty() {
            to.append(&card([fact(&tr("Time zone"), &tr("The time service isn't running"), &says(""))]));
            return;
        }
        let name = tr("Set the time by itself");
        let s = switch(&name, automatic, |on| words(&["timedatectl", "set-ntp", if on { "true" } else { "false" }]));
        let names: Vec<String> = zones.iter().map(|z| z.replace('_', " ")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let d = long_list(&tr("Time zone"), &names, zones.iter().position(|z| *z == zone));
        on_choice(&d, move |i| Some(words(&["timedatectl", "set-timezone", zones.get(i)?])));
        to.append(&card([fact(&name, &tr("From a time server"), &s), fact(&tr("Time zone"), "", &d)]));
    })
}

/// Chooses a place by its name, for the clocks under the calendar.
pub fn places(live: &Live) -> gtk::Widget {
    let read = || -> Vec<String> { ask(&["timedatectl", "list-timezones"]).unwrap_or_default().lines().map(String::from).collect() };
    let live = live.clone();
    later(read, move |to, zones| {
        if zones.is_empty() {
            return;
        }
        let names: Vec<String> = zones.iter().map(|z| z.replace('_', " ")).collect();
        let d = long_list(&tr("Clock of another place"), &names.iter().map(String::as_str).collect::<Vec<_>>(), None);
        d.connect_selected_notify(move |d| {
            let Some(zone) = zones.get(d.selected() as usize) else { return };
            let iterum_ui::Value::Records(mut all) = live.value("clocks", "place") else { return };
            let name = iterum_ui::Value::Text(zone.clone());
            if !all.iter().any(|r| r.get("zone") == Some(&name)) {
                all.push([("zone".to_string(), name)].into());
                if let Err(e) = live.set("clocks", "place", Some(iterum_ui::Value::Records(all))) {
                    eprintln!("{e}");
                }
            }
            d.set_selected(gtk::INVALID_LIST_POSITION);
        });
        to.append(&card([fact(
            &tr("Clock of another place"),
            &tr("It stands under the calendar, which opens with the clock on the bar"),
            &d,
        )]));
    })
}

pub fn language() -> gtk::Widget {
    let read = || {
        let root = iter::system::Root::to_read();
        let now = iter::language::now(&root);
        let mut all = iter::language::all(&root);
        // One this system doesn't know, such as "C". Else the list would claim it is its first line.
        if !all.iter().any(|l| l.id == now) {
            all.insert(0, iter::language::Language { id: now.clone(), name: now.clone() });
        }
        (all, now)
    };
    later(read, |to, (all, now)| {
        let names: Vec<&str> = all.iter().map(|l| l.name.as_str()).collect();
        let d = long_list(&tr("Language"), &names, all.iter().position(|l| l.id == now));
        on_choice(&d, move |i| Some(words(&["pkexec", "/usr/bin/iter", "language", &all.get(i)?.id])));
        to.append(&card([fact(&tr("Language"), &tr("For everyone on this PC, from the next login on"), &d)]));
    })
}

// -- cameras

/// Switches every camera on or off for all programs.
pub fn camera_switch() -> gtk::Widget {
    later(
        || iter::camera::is_off(&iter::system::Root::to_read()),
        |to, off| {
            let s = switch(&tr("Cameras"), !off, |on| words(&["pkexec", "/usr/bin/iter", "camera", if on { "on" } else { "off" }]));
            let help = tr("Switched off, no program at all can use a camera. While one does, a sign stands on the bar.");
            to.append(&card([fact(&tr("Cameras"), &help, &s)]));
        },
    )
}

pub fn camera() -> gtk::Widget {
    later(
        || (iterum_system::camera::list(), iter::camera::is_off(&iter::system::Root::to_read())),
        |to, (all, off)| {
            let s = switch(&tr("Cameras"), !off, |on| words(&["pkexec", "/usr/bin/iter", "camera", if on { "on" } else { "off" }]));
            let help = tr("Switched off, no program at all can use a camera. While one does, a sign stands on the bar.");
            to.append(&card([fact(&tr("Cameras"), &help, &s)]));
            if all.is_empty() && !off {
                to.append(&card([fact(&tr("There is no camera"), &tr("Connect one, and open this page again"), &gtk::Label::new(None))]));
            }
            for c in all {
                let see = named_button(&tr("See its picture"), &format!("{}: {}", tr("See its picture"), c.name));
                let device = c.device.clone();
                see.connect_clicked(move |_| {
                    if let Err(e) = iterum_system::camera::picture(&device).spawn() {
                        eprintln!("The picture of {device}: {e}");
                    }
                });
                let mut rows = vec![fact(&c.name, &c.device, &see)];
                for d in c.dials {
                    let name = match d.id.as_str() {
                        "brightness" => tr("Brightness"),
                        "contrast" => tr("Contrast"),
                        "saturation" => tr("Strength of colours"),
                        "sharpness" => tr("Sharpness"),
                        _ => tr("Zoom"),
                    };
                    let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, d.min.into(), d.max.into(), d.step.into());
                    slider.set_value(d.now.into());
                    slider.set_width_request(180);
                    slider.set_valign(gtk::Align::Center);
                    slider.add_mark(d.usual.into(), gtk::PositionType::Bottom, None);
                    slider.update_property(&[Property::Label(&format!("{name}, {}", c.name))]);
                    let (device, id) = (c.device.clone(), d.id.clone());
                    slider.connect_value_changed(move |s| {
                        if let Err(e) = iterum_system::camera::turn(&device, &id, s.value() as i32) {
                            eprintln!("{id}: {e}");
                        }
                    });
                    rows.push(fact(&name, "", &slider));
                }
                to.append(&card(rows));
            }
        },
    )
}

// -- network

/// Our own command does it, as for somebody who types it.
fn net(args: &[&str]) -> Vec<String> {
    words(&[&["iterumctl", "network"], args].concat())
}

/// Reads and draws the page again.
fn network_again(page: &glib::WeakRef<gtk::Box>) {
    if let Some(page) = page.upgrade() {
        while let Some(c) = page.first_child() {
            page.remove(&c);
        }
        page.append(&network());
    }
}

/// What is wrong with the address of the proxy, and whether updates use it too. Empty while nothing uses an address.
pub fn proxy(live: &Live) -> gtk::Widget {
    use iterum_components::{Proxy, ProxyHow, Server};
    let to = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let fill = {
        let (to, live) = (to.clone(), live.clone());
        move || {
            while let Some(c) = to.first_child() {
                to.remove(&c);
            }
            let p: Proxy = live.get();
            if p.how != ProxyHow::Address {
                return;
            }
            if let Err(e) = Server::parse(&p.address) {
                let l = gtk::Label::builder().label(tr(&e)).xalign(0.0).wrap(true).build();
                l.add_css_class("bad");
                to.append(&l);
                return;
            }
            let on = iter::proxy::now(&iter::system::Root::to_read())
                .is_some_and(|k| (k.address, k.except) == (p.address.clone(), p.except.clone()));
            let name = tr("Proxy also for updates");
            let s = switch(&name, on, move |on| {
                let mut line = words(&["pkexec", "/usr/bin/iter", "proxy"]);
                if on {
                    line.push(p.address.clone());
                    line.extend(p.except.clone());
                } else {
                    line.push("off".into());
                }
                line
            });
            to.append(&card([fact(&name, &tr("Updates and the services of this PC go through this proxy too"), &s)]));
        }
    };
    fill();
    live.follow(&to, move |_| fill());
    to.upcast()
}

fn hotspot_row(page: &gtk::Box, spot: Option<&iterum_system::network::Hotspot>) -> gtk::ListBoxRow {
    let help = match spot {
        Some(h) => format!("{} {}, {} {}", tr("Name:"), h.name, tr("password:"), h.password),
        None => {
            tr("Gives the network of this PC to others over Wi-Fi. A Wi-Fi card that is connected usually has to leave its own network.")
        }
    };
    let s = gtk::Switch::builder().active(spot.is_some()).valign(gtk::Align::Center).build();
    s.update_property(&[Property::Label(&tr("Hotspot"))]);
    let page = page.downgrade();
    s.connect_state_set(move |s, on| {
        let (page, s) = (page.clone(), s.clone());
        s.set_sensitive(false);
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || iterum_system::network::set_hotspot(on)).await.unwrap_or_else(|_| Err(String::new()));
            if let Err(e) = r {
                gtk::AlertDialog::builder()
                    .message(tr("The hotspot doesn't work"))
                    .detail(tr(&e))
                    .build()
                    .show(s.root().and_downcast::<gtk::Window>().as_ref());
            }
            network_again(&page);
        });
        glib::Propagation::Proceed
    });
    fact(&tr("Hotspot"), &help, &s)
}

/// Shows a code that a guest's phone reads.
fn show_code(from: &gtk::Button) {
    let from = from.clone();
    glib::spawn_future_local(async move {
        let window = from.root().and_downcast::<gtk::Window>();
        let r = gio::spawn_blocking(|| iterum_system::network::share(None)).await.unwrap_or_else(|_| Err(String::new()));
        let c = match r {
            Ok(c) => c,
            Err(e) => {
                gtk::AlertDialog::builder().message(tr("There is no code")).detail(tr(&e)).build().show(window.as_ref());
                return;
            }
        };
        let picture = gtk::DrawingArea::builder().content_width(280).content_height(280).build();
        picture.set_accessible_role(gtk::AccessibleRole::Img);
        picture.update_property(&[Property::Label(&tr("Code with name and password of the network"))]);
        picture.set_draw_func(move |_, cr, w, h| {
            // Always black on white, or phones don't see it.
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cr.paint();
            cr.set_source_rgb(0.0, 0.0, 0.0);
            cr.set_antialias(gtk::cairo::Antialias::None);
            let one = f64::from(w.min(h)) / (c.size + 8) as f64;
            for (i, _) in c.black.iter().enumerate().filter(|b| *b.1) {
                cr.rectangle((i % c.size + 4) as f64 * one, (i / c.size + 4) as f64 * one, one, one);
            }
            let _ = cr.fill();
        });
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
            m(column.upcast_ref(), 18);
        }
        column.append(&picture);
        column.append(&gtk::Label::builder().label(tr("Point the camera of a phone at it to join.")).wrap(true).build());
        let w = gtk::Window::builder().title(tr("Share the network")).modal(true).resizable(false).child(&column).build();
        w.set_transient_for(window.as_ref());
        let keys = gtk::EventControllerKey::new();
        let weak = w.downgrade();
        keys.connect_key_pressed(move |_, k, _, _| {
            if k == gtk::gdk::Key::Escape
                && let Some(w) = weak.upgrade()
            {
                w.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        w.add_controller(keys);
        w.present();
    });
}

fn dns_row(page: &gtk::Box, now: &[String]) -> gtk::ListBoxRow {
    use iterum_system::network::SERVERS;
    let mut names = vec![tr("Of the network"), "Cloudflare".into(), "Quad9".into(), "Google".into()];
    let at = match now.join(" ") {
        t if t.is_empty() => 0,
        t => SERVERS.iter().position(|s| s.1 == t).map_or_else(
            || {
                names.push(t.clone());
                names.len() - 1
            },
            |i| i + 1,
        ),
    };
    let list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
    list.set_valign(gtk::Align::Center);
    list.set_selected(at as u32);
    list.update_property(&[Property::Label(&tr("Name servers"))]);
    let page = page.downgrade();
    list.connect_selected_notify(move |l| {
        let what = match l.selected() {
            0 => "auto",
            i => SERVERS.get(i as usize - 1).map_or("", |s| s.0),
        };
        if !what.is_empty() {
            let page = page.clone();
            act(l, net(&["dns", what]), move |_| network_again(&page));
        }
    });
    fact(&tr("Name servers"), &tr("Who turns a name such as wikipedia.org into an address. They can see which sites you open."), &list)
}

pub fn network() -> gtk::Widget {
    later(iterum_system::network::read, |to, n| {
        if !n.running {
            to.append(&card([fact(&tr("Network"), &tr("The network service isn't running"), &says(&tr("Off")))]));
            return;
        }
        let mut rows = Vec::new();
        if let Some(on) = n.wifi {
            let help = if n.wireless {
                format!("{} {}", tr("Connected to"), n.name)
            } else {
                tr("Not connected. Networks are in quick settings.")
            };
            rows.push(fact(&tr("Wi-Fi"), &help, &switch(&tr("Wi-Fi"), on, |on| net(&["wifi", if on { "on" } else { "off" }]))));
        }
        if n.wireless {
            let s = switch(&tr("Hide this PC"), n.hidden, |on| net(&["hide", if on { "on" } else { "off" }]));
            rows.push(fact(&tr("Hide this PC"), &tr("An address of its own in this network, from the next connection on"), &s));
        }
        rows.push(fact(&tr("Cable"), &tr("Network over a cable"), &says(&if n.wired { tr("Connected") } else { tr("Not connected") })));
        to.append(&card(rows));
        let mut rows = Vec::new();
        if !n.name.is_empty() {
            rows.push(dns_row(to, &n.dns));
            let s = switch(&tr("Costs by the amount"), n.metered, |on| net(&["metered", if on { "on" } else { "off" }]));
            rows.push(fact(
                &tr("Costs by the amount"),
                &tr("For a phone or a network with a limit. Programs then wait with big downloads."),
                &s,
            ));
        }
        if n.wifi.is_some() {
            rows.push(hotspot_row(to, n.hotspot.as_ref()));
        }
        if n.wireless || n.hotspot.is_some() {
            let b = named_button(&tr("Show"), &tr("Show the code for a phone"));
            b.connect_clicked(show_code);
            rows.push(fact(&tr("Share with a phone"), &tr("A code with the name and the password, so nobody has to type them"), &b));
        }
        if !rows.is_empty() {
            to.append(&card(rows));
        }
        let mut rows: Vec<_> = n
            .vpns
            .iter()
            .map(|v| {
                let id = v.name.clone();
                let s = switch(&v.name, v.on, move |on| net(&["vpn", &id, if on { "on" } else { "off" }]));
                fact(&v.name, &tr("Hides what you do from the network you are in"), &s)
            })
            .collect();
        let add = named_button(&tr("Add"), &tr("Add a VPN from a file"));
        let page = to.downgrade();
        add.connect_clicked(move |b| {
            let (b, page) = (b.clone(), page.clone());
            glib::spawn_future_local(async move {
                let window = b.root().and_downcast::<gtk::Window>();
                let Ok(f) = gtk::FileDialog::builder().title(tr("A WireGuard or OpenVPN file")).build().open_future(window.as_ref()).await
                else {
                    return;
                };
                let Some(p) = f.path() else { return };
                act(&b, net(&["vpn", "add", &p.to_string_lossy()]), move |fine| {
                    if fine {
                        network_again(&page);
                    }
                });
            });
        });
        rows.push(fact(
            &tr("VPN"),
            &if n.vpns.is_empty() { tr("None yet") } else { tr("From a file of your provider or your work") },
            &add,
        ));
        to.append(&card(rows));
    })
}

// -- battery

pub fn power() -> gtk::Widget {
    use iterum_system::power::{self, Mode};
    let read = || {
        let level = power::battery().and_then(|b| {
            let get = |n: &str| std::fs::read_to_string(b.join(n)).ok().map(|t| t.trim().to_string());
            Some((get("capacity")?, get("status").unwrap_or_default()))
        });
        (level, power::mode(), power::modes(), power::limit())
    };
    later(read, |to, (battery, mode, modes, limit)| {
        let mut rows = Vec::new();
        if let Some((percent, state)) = battery {
            let state = match state.as_str() {
                "Charging" => tr("Charging"),
                "Full" => tr("Full"),
                "Not charging" => tr("Plugged in"),
                _ => tr("In use"),
            };
            rows.push(fact(&tr("Battery"), &state, &says(&format!("{percent} %"))));
        }
        if let Some(mode) = mode {
            let name = |m: &Mode| match m {
                Mode::Saver => tr("Longer battery"),
                Mode::Balanced => tr("Balanced"),
                Mode::Fast => tr("Speed"),
            };
            let words: Vec<String> = modes.iter().map(name).collect();
            let list = gtk::DropDown::from_strings(&words.iter().map(String::as_str).collect::<Vec<_>>());
            list.set_valign(gtk::Align::Center);
            list.set_selected(modes.iter().position(|m| *m == mode).unwrap_or(0) as u32);
            iterum_ui::controls::name_list(&list, &tr("Mode"));
            list.connect_selected_notify(move |l| {
                if let Some(m) = modes.get(l.selected() as usize).copied() {
                    tell(l, move || power::set_mode(m));
                }
            });
            rows.push(fact(&tr("Mode"), &tr("Speed or a longer battery"), &list));
        }
        if let Some(on) = limit {
            let s = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
            s.update_property(&[Property::Label(&tr("Stop charging at 80 %"))]);
            s.connect_active_notify(|s| {
                let on = s.is_active();
                tell(s, move || power::set_limit(on));
            });
            rows.push(fact(&tr("Stop charging at 80 %"), &tr("A battery that is always full gets old sooner"), &s));
        }
        if !rows.is_empty() {
            to.append(&card(rows));
        }
    })
}

/// Does something elsewhere, and says when it didn't work.
fn tell(from: &impl IsA<gtk::Widget>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    let window = from.root().and_downcast::<gtk::Window>();
    glib::spawn_future_local(async move {
        if let Ok(Err(e)) = gio::spawn_blocking(f).await {
            gtk::AlertDialog::builder().message(tr("This couldn't be changed")).detail(tr(&e)).modal(true).build().show(window.as_ref());
        }
    });
}

// -- security

/// Whether the folder with the system lies on an encrypted disk.
fn encrypted() -> Option<bool> {
    let source = ask(&["findmnt", "-no", "SOURCE", "/"])?;
    let device = source.split('[').next()?.to_string();
    // From the file system down to the disk. One of them is the encryption, if there is any.
    Some(
        ask(&["lsblk", "-sno", "TYPE", &device])?
            .lines()
            .any(|l| l.trim().trim_start_matches(|c: char| !c.is_ascii_alphabetic()) == "crypt"),
    )
}

pub fn security() -> gtk::Widget {
    let word = |v: Option<bool>| match v {
        Some(true) => tr("On"),
        Some(false) => tr("Off"),
        None => tr("Not known"),
    };
    later(
        || {
            (
                encrypted(),
                iter::firewall::is_on(),
                iter::firewall::open(&iter::system::Root::to_read()),
                Path::new("/usr/bin/flatpak").exists(),
                iter::secure::state(&iter::system::Root::to_read()),
                iter::usb::is_on(&iter::system::Root::to_read()),
            )
        },
        move |to, (disk, wall, open, flatpak, start, usb)| {
            let mut rows = vec![fact(
                &tr("Disk encryption"),
                &tr("Your files can't be read without the password. Chosen when installing."),
                &says(&word(disk)),
            )];
            if start.possible {
                let help = tr("The PC starts only what is signed, so nobody can change it while the PC is off");
                if start.on && start.signed {
                    rows.push(fact(&tr("Secure Boot"), &help, &says(&tr("On"))));
                } else {
                    let b = named_button(&tr("Turn on"), &tr("Turn on Secure Boot"));
                    b.connect_clicked(|b| {
                        // It has something to read and to answer, such as about BitLocker.
                        let line = "sudo iter secure-boot on; echo; read -rp 'Press Enter to close. '";
                        act(b, words(&["iterum-terminal", "--", "bash", "-c", line]), |_| {});
                    });
                    rows.push(fact(&tr("Secure Boot"), &help, &b));
                }
            }
            let name = tr("New USB devices wait while the screen is locked");
            rows.push(fact(
                &name,
                &tr("What somebody plugs in while you are away is used only after you unlock"),
                &switch(&name, usb, |on| words(&["pkexec", "/usr/bin/iter", "usb", if on { "on" } else { "off" }])),
            ));
            if flatpak {
                rows.push(fact(&tr("Programs from the store"), &tr("Those from Flathub run in a sandbox"), &says(&tr("On"))));
            }
            to.append(&card(rows));

            let name = tr("Firewall");
            let mut rows = vec![fact(
                &name,
                &tr("Nothing from outside gets in, except what is switched on below"),
                &switch(&name, wall, |on| words(&["pkexec", "/usr/bin/iter", "firewall", if on { "on" } else { "off" }])),
            )];
            // Those people know by name, then what was opened by number.
            let mut left = open.clone();
            for (id, about, _) in iter::firewall::KNOWN {
                let doors = iter::firewall::doors(id).unwrap_or_default();
                let all = doors.iter().all(|d| open.contains(d));
                if all {
                    left.retain(|d| !doors.contains(d));
                }
                let s = switch(&tr(about), all, move |on| {
                    words(&["pkexec", "/usr/bin/iter", "firewall", if on { "allow" } else { "forbid" }, id])
                });
                rows.push(fact(&tr(about), &doors.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "), &s));
            }
            for d in left {
                let d = d.to_string();
                let n = d.clone();
                let s =
                    switch(&n, true, move |on| words(&["pkexec", "/usr/bin/iter", "firewall", if on { "allow" } else { "forbid" }, &d]));
                rows.push(fact(&n, &tr("Opened by number"), &s));
            }
            to.append(&card(rows));
        },
    )
}

// -- about

fn processor() -> String {
    let t = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let name = t.lines().find_map(|l| l.strip_prefix("model name")?.split_once(':').map(|(_, n)| n.trim().to_string())).unwrap_or_default();
    short(&name)
}

/// The name of a processor without what is on every sticker.
fn short(name: &str) -> String {
    let name = name.split(" @").next().unwrap_or(name).replace("(R)", "").replace("(TM)", "").replace(" CPU", "").replace(" Processor", "");
    name.split_whitespace().filter(|w| !w.ends_with("-Core")).collect::<Vec<_>>().join(" ")
}

pub fn about() -> gtk::Widget {
    let read = || {
        let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let get = |k: &str| os.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(|v| v.trim_matches('"').to_string());
        let s = Sample::take();
        let graphics = ask(&["lspci", "-mm"]).map(|t| {
            t.lines()
                .filter(|l| l.contains("\"VGA") || l.contains("\"3D") || l.contains("\"Display"))
                .filter_map(|l| {
                    let n = l.split('"').nth(5)?;
                    // The name for people is in square brackets, if there is one.
                    Some(n.rsplit_once('[').map_or(n, |(_, b)| b.trim_end_matches(']')).to_string())
                })
                .collect::<Vec<_>>()
        });
        let name = get("NAME").unwrap_or_else(|| "Linux".into());
        let version = get("VERSION_ID").or_else(|| get("BUILD_ID")).unwrap_or_default();
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string();
        (name, version, kernel, processor(), threads, s.since(&s).memory, graphics.unwrap_or_default(), Path::new("/usr/bin/iter").exists())
    };
    later(read, |to, (name, version, kernel, cpu, threads, memory, graphics, iter)| {
        let mut rows = vec![
            fact(&name, &format!("Linux {kernel}"), &says(&version)),
            fact(&tr("Processor"), &format!("{threads} {}", tr("threads")), &says(&cpu)),
            fact(&tr("Memory"), &format!("{} {}", size(memory.used), tr("in use")), &says(&size(memory.total))),
        ];
        for g in graphics {
            rows.push(fact(&tr("Graphics"), "", &says(&g)));
        }
        if iter {
            let b = named_button(&tr("Choose"), &tr("Go back to how it was before"));
            b.connect_clicked(|b| {
                let line = "iter snapshots; echo; read -rp 'Number to go back to, or Enter to leave: ' n; [ -z \"$n\" ] || sudo iter rollback \"$n\"; read -rp 'Press Enter to close. '";
                act(b, words(&["iterum-terminal", "--", "bash", "-c", line]), |_| {});
            });
            rows.push(fact(&tr("Go back"), &tr("To how it was before the last update"), &b));
            let b = named_button(&tr("Start over"), &tr("Start over"));
            b.connect_clicked(start_over);
            let help = tr("The system as it was on the first day. Everybody's files stay, programs you installed go");
            rows.push(fact(&tr("Start over"), &help, &b));
        }
        to.append(&card(rows));
    })
}

/// Asks first, because programs go away.
fn start_over(b: &gtk::Button) {
    let d = gtk::AlertDialog::builder()
        .modal(true)
        .message(tr("Start over?"))
        .detail(tr("The system becomes as it was on the first day. Everybody's files stay. Programs that were installed since then, and changes to the system, go. It can be taken back from the start menu."))
        .buttons([tr("Cancel"), tr("Keep how the desktop looks"), tr("Settings of the desktop, too")])
        .cancel_button(0)
        .default_button(0)
        .build();
    let (b, window) = (b.clone(), b.root().and_downcast::<gtk::Window>());
    d.choose(window.as_ref(), gio::Cancellable::NONE, move |r| {
        let mut line = words(&["pkexec", "/usr/bin/iter", "start-over", "--yes"]);
        match r {
            Ok(1) => {}
            Ok(2) => line.push("--settings".into()),
            _ => return,
        }
        let window = b.root().and_downcast::<gtk::Window>();
        act(&b, line, move |fine| {
            if fine {
                let d = gtk::AlertDialog::builder().modal(true).message(tr("Ready")).detail(tr("Restart the PC to begin again.")).build();
                d.show(window.as_ref());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processors_have_short_names() {
        assert_eq!(short("12th Gen Intel(R) Core(TM) i7-12650H"), "12th Gen Intel Core i7-12650H");
        assert_eq!(short("AMD Ryzen 7 5800X 8-Core Processor"), "AMD Ryzen 7 5800X");
        assert_eq!(short("Intel(R) Celeron(R) CPU N3060 @ 1.60GHz"), "Intel Celeron N3060");
    }
}
