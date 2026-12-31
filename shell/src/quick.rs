// SPDX-License-Identifier: GPL-3.0-or-later
//! Quick settings: network, sound, brightness and switches used every day.

use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::{QuickSettings, Scheme, Theme, Tile};
use iterum_schema::{Choice, Value};
use iterum_ui::tr;

use crate::panel::{Menu, Place, clear, heading};
use crate::shell;
use crate::status::{Network, Now};

pub struct Quick {
    menu: Rc<Menu>,
    sheet: gtk::Box,
    stack: gtk::Stack,
    awake: RefCell<Option<std::process::Child>>,
    made: Cell<bool>,
}

pub fn network_words(n: &Now) -> String {
    match &n.network {
        Network::None => tr("Not connected"),
        Network::Wired => tr("Connected by cable"),
        Network::Wifi(name, _) => name.clone(),
        Network::Connecting => tr("Connecting…"),
    }
}

type More = Option<(String, Rc<dyn Fn()>)>;

/// One upright slider with its number above and its sign below. The sign opens the choice of devices.
fn fader(short: &str, name: &str, value: u32, more: More, set: fn(u32), read: fn(&Now) -> (&'static str, u32)) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 7);
    column.add_css_class("fader");
    let number = gtk::Label::new(Some(&value.to_string()));
    number.add_css_class("value");
    let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, 0.0, 100.0, 5.0);
    scale.set_inverted(true);
    scale.set_value(f64::from(value));
    scale.set_halign(gtk::Align::Center);
    scale.update_property(&[Property::Label(name)]);
    let n = number.clone();
    scale.connect_value_changed(move |s| {
        let v = s.value().round() as u32;
        n.set_label(&v.to_string());
        set(v);
    });
    let image = gtk::Image::builder().pixel_size(20).build();
    column.append(&number);
    column.append(&scale);
    match more {
        Some((words, f)) => {
            let b = gtk::Button::builder().child(&image).tooltip_text(&words).halign(gtk::Align::Center).build();
            b.add_css_class("flat");
            b.update_property(&[Property::Label(&words)]);
            b.connect_clicked(move |_| f());
            column.append(&b);
        }
        None => {
            image.set_margin_top(8);
            image.set_margin_bottom(8);
            column.append(&image);
        }
    }
    let l = gtk::Label::new(Some(short));
    l.add_css_class("muted");
    l.add_css_class("small");
    column.append(&l);
    let (image, scale) = (image.downgrade(), scale.downgrade());
    shell().status.follow(move |n| {
        let (Some(i), Some(s)) = (image.upgrade(), scale.upgrade()) else { return false };
        let (icon, value) = read(n);
        i.set_icon_name(Some(icon));
        if (s.value() - f64::from(value)).abs() > 1.0 && !s.state_flags().contains(gtk::StateFlags::ACTIVE) {
            s.set_value(f64::from(value));
        }
        true
    });
    column.upcast()
}

impl Quick {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let sheet = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sheet.add_css_class("sheet");
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::SlideLeftRight)
            .transition_duration(160)
            .vhomogeneous(false)
            .interpolate_size(true)
            .build();
        sheet.append(&stack);
        let menu = Menu::new(app, "quick", Place::End, &sheet);
        menu.window.update_property(&[Property::Label(&tr("Quick settings"))]);
        let me = Rc::new(Self { menu, sheet, stack, awake: RefCell::default(), made: Cell::new(false) });
        let weak = Rc::downgrade(&me);
        me.menu.on_open(move || {
            if let Some(m) = weak.upgrade() {
                shell().status.read_soon();
                m.fill();
            }
        });
        me
    }

    pub fn toggle(&self) {
        self.menu.toggle();
    }

    fn fill(self: &Rc<Self>) {
        let set = shell().live.get::<QuickSettings>();
        self.sheet.set_size_request(set.width as i32, -1);
        clear(&self.stack);
        if set.mixer {
            return self.mixer(&set);
        }
        let page = gtk::Box::new(gtk::Orientation::Vertical, 11);
        let grid = gtk::Grid::builder().column_spacing(9).row_spacing(9).column_homogeneous(true).build();
        let mut at = 0;
        for t in &set.tiles {
            if let Some(w) = self.tile(*t) {
                grid.attach(&w, at % set.columns as i32, at / set.columns as i32, 1, 1);
                at += 1;
            }
        }
        page.append(&grid);
        page.append(&self.sliders());
        if let Some(m) = shell().status.now().music {
            page.append(&music(&m.title, &m.artist, m.playing));
        }
        page.append(&self.foot());
        self.stack.add_named(&page, Some("home"));
        self.stack.set_visible_child_name("home");
        self.made.set(true);
    }

    fn foot(self: &Rc<Self>) -> gtk::Widget {
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        foot.add_css_class("foot");
        if let Some(b) = shell().status.now().battery {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            line.append(&gtk::Image::builder().icon_name(shell().status.now().battery_icon().unwrap_or_default()).pixel_size(18).build());
            let left = match (b.charging, b.minutes_left) {
                (true, _) => format!(", {}", tr("charging")),
                (_, 60..) => format!(", {} {}", b.minutes_left / 60, tr("hours left")),
                (_, 1..) => format!(", {} {}", b.minutes_left, tr("min left")),
                _ => String::new(),
            };
            line.append(&gtk::Label::new(Some(&format!("{} %{left}", b.percent))));
            foot.append(&line);
        }
        let mixer = shell().live.get::<QuickSettings>().mixer;
        let space = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        space.set_hexpand(true);
        let with_word = |icon: &str, word: String| {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            line.append(&gtk::Image::builder().icon_name(icon).pixel_size(18).build());
            line.append(&gtk::Label::new(Some(&word)));
            let b = gtk::Button::builder().child(&line).build();
            b.add_css_class("flat");
            b.update_property(&[Property::Label(&word)]);
            b
        };
        if mixer {
            foot.append(&space);
            let shot = with_word("applets-screenshooter-symbolic", tr("Screenshot"));
            let weak = Rc::downgrade(self);
            shot.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.switch(Tile::Screenshot, true);
                }
            });
            foot.append(&shot);
        }
        let settings = with_word("emblem-system-symbolic", if mixer { tr("Settings") } else { tr("All settings") });
        let weak = Rc::downgrade(self);
        settings.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.menu.close();
            }
            shell().open_settings("");
        });
        foot.append(&settings);
        foot.upcast()
    }

    /// Upright sliders with the switches beside them.
    fn mixer(self: &Rc<Self>, set: &QuickSettings) {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 18);
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 28);
        let faders = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let n = shell().status.now();
        if let Some(v) = n.brightness {
            faders.append(&fader(
                &tr("Screen"),
                &tr("Brightness"),
                v,
                None,
                |v| shell().status.set_brightness(v),
                |n| ("display-brightness-symbolic", n.brightness.unwrap_or(0)),
            ));
        }
        let devices = |name: String| {
            let weak = Rc::downgrade(self);
            let f: Rc<dyn Fn()> = Rc::new(move || {
                if let Some(m) = weak.upgrade() {
                    m.sound();
                }
            });
            Some((name, f))
        };
        if n.has_sound {
            let more = devices(tr("Choose speakers"));
            faders.append(&fader(
                &tr("Sound"),
                &tr("Volume"),
                n.volume,
                more,
                |v| shell().status.set_volume(v),
                |n| (n.volume_icon(), n.volume),
            ));
        }
        if n.has_mic {
            let more = devices(tr("Choose a microphone"));
            faders.append(&fader(
                &tr("Mic"),
                &tr("Microphone"),
                n.mic_volume,
                more,
                |v| shell().status.set_mic_volume(v),
                |n| (n.mic_icon(), n.mic_volume),
            ));
        }
        both.append(&faders);
        let switches = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
        switches.add_css_class("switches");
        for w in set.tiles.iter().filter(|t| **t != Tile::Screenshot).filter_map(|t| self.tile_as(*t, true)) {
            switches.append(&w);
        }
        both.append(&switches);
        page.append(&both);
        page.append(&self.foot());
        self.stack.add_named(&page, Some("home"));
        self.stack.set_visible_child_name("home");
        self.made.set(true);
    }

    fn tile(self: &Rc<Self>, t: Tile) -> Option<gtk::Widget> {
        self.tile_as(t, false)
    }

    /// One button. `None` when this PC doesn't have what it switches.
    fn tile_as(self: &Rc<Self>, t: Tile, line: bool) -> Option<gtk::Widget> {
        let s = shell();
        let n = s.status.now();
        let theme: Theme = s.live.get();
        let dark = iterum_ui::theme::is_dark(&theme);
        let quiet = s.live.get::<iterum_components::Notifications>().do_not_disturb;
        let (icon, name, on): (&str, String, bool) = match t {
            Tile::Wifi if !n.has_wifi => return None,
            Tile::Wifi => (if n.wifi_on { n.network_icon() } else { "network-wireless-disabled-symbolic" }, tr("Wi-Fi"), n.wifi_on),
            Tile::Bluetooth if !n.has_bluetooth => return None,
            Tile::Bluetooth => {
                (if n.bluetooth_on { "bluetooth-active-symbolic" } else { "bluetooth-disabled-symbolic" }, tr("Bluetooth"), n.bluetooth_on)
            }
            Tile::AirplaneMode if !n.has_wifi && !n.has_bluetooth => return None,
            Tile::AirplaneMode => ("airplane-mode-symbolic", tr("Airplane mode"), !n.wifi_on && !n.bluetooth_on),
            Tile::DoNotDisturb => (if quiet { "notification-disabled-symbolic" } else { "notification-symbolic" }, tr("Quiet"), quiet),
            Tile::DarkMode => ("weather-clear-night-symbolic", tr("Dark"), dark),
            // The compositor can't change screen colours yet, so there is nothing to switch.
            Tile::NightLight => return None,
            Tile::PowerSaver => ("power-profile-power-saver-symbolic", tr("Save battery"), n.saver?),
            Tile::Tiling => ("view-dual-symbolic", tr("Tiles"), self.layout_on()),
            Tile::StayAwake => ("preferences-desktop-screensaver-symbolic", tr("Stay awake"), self.awake.borrow().is_some()),
            Tile::Screenshot => ("applets-screenshooter-symbolic", tr("Capture"), false),
        };
        let round = shell().live.get::<QuickSettings>().round;
        // The sign, the name, and in a second line how it is.
        let state = match t {
            Tile::Wifi => match &n.network {
                Network::Wifi(w, _) => w.clone(),
                _ => String::new(),
            },
            Tile::Bluetooth if n.bluetooth_on && n.bluetooth_devices > 0 => format!("{} {}", n.bluetooth_devices, tr("connected")),
            _ => String::new(),
        };
        let image = gtk::Image::builder().icon_name(icon).pixel_size(21).build();
        image.add_css_class("sign-of");
        let label = gtk::Label::builder().label(&name).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
        label.add_css_class("tile-name");
        let below = gtk::Label::builder().label(&state).xalign(0.0).ellipsize(pango::EllipsizeMode::End).visible(!state.is_empty()).build();
        below.add_css_class("tile-state");
        let column = gtk::Box::new(
            if line || round { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical },
            if line {
                12
            } else if round {
                10
            } else {
                0
            },
        );
        if !line && !round {
            image.set_halign(gtk::Align::Start);
            image.set_margin_bottom(8);
        }
        column.append(&image);
        if line {
            label.set_hexpand(true);
            column.append(&label);
            column.append(&below);
            // Off is a circle and on a square, so it doesn't need colour to be read.
            let sign = gtk::Box::builder().valign(gtk::Align::Center).build();
            sign.add_css_class("sign");
            column.append(&sign);
        } else {
            let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
            words.append(&label);
            words.append(&below);
            column.append(&words);
        }
        let b = gtk::ToggleButton::builder().child(&column).active(on).build();
        if !line {
            b.add_css_class("tile");
            if round {
                b.add_css_class("round");
            }
        }
        if on {
            b.add_css_class("on");
        }
        b.update_property(&[Property::Label(&name)]);
        let weak = Rc::downgrade(self);
        b.connect_clicked(move |b| {
            let Some(m) = weak.upgrade() else { return };
            let on = b.is_active();
            m.switch(t, on);
            if on { b.add_css_class("on") } else { b.remove_css_class("on") }
        });
        if t == Tile::Wifi {
            // The arrow beside it opens the list of networks.
            let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            both.add_css_class("linked");
            b.set_hexpand(true);
            both.append(&b);
            let more = iterum_ui::controls::icon_button("go-next-symbolic", &tr("Choose a Wi-Fi network"));
            let weak = Rc::downgrade(self);
            more.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.networks();
                }
            });
            both.append(&more);
            return Some(both.upcast());
        }
        Some(b.upcast())
    }

    fn layout_on(&self) -> bool {
        let s = shell().desk.state().clone();
        let now = s.screens.iter().find(|x| x.focused).map(|x| x.desktop);
        s.desktops.iter().find(|d| Some(d.number) == now).is_some_and(|d| d.layout != "floating")
    }

    fn switch(self: &Rc<Self>, t: Tile, on: bool) {
        let s = shell();
        let set = |part: &str, key: &str, v: Value| {
            if let Err(e) = s.live.set(part, key, Some(v)) {
                eprintln!("{e}");
            }
        };
        match t {
            Tile::Wifi => s.status.set_wifi(on),
            Tile::Bluetooth => s.status.set_bluetooth(on),
            Tile::AirplaneMode => {
                s.status.set_wifi(!on);
                s.status.set_bluetooth(!on);
            }
            Tile::DoNotDisturb => set("notifications", "do-not-disturb", Value::Bool(on)),
            Tile::DarkMode => set("theme", "scheme", Value::Text(if on { Scheme::Dark } else { Scheme::Light }.as_str().into())),
            Tile::PowerSaver => s.status.set_saver(on),
            Tile::Tiling => s.desk.do_to("layout", if on { "dwindle" } else { "floating" }),
            Tile::StayAwake => {
                if let Some(mut c) = self.awake.borrow_mut().take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                if on {
                    let c = Command::new("systemd-inhibit")
                        .args(["--what=idle:sleep", "--who=IterumOS", "--why=Stay awake", "sleep", "infinity"])
                        .spawn();
                    *self.awake.borrow_mut() = c.ok();
                }
            }
            Tile::Screenshot => {
                self.menu.close();
                glib::timeout_add_local_once(std::time::Duration::from_millis(250), || crate::shot::take("tools", None));
            }
            Tile::NightLight => {}
        }
    }

    fn sliders(self: &Rc<Self>) -> gtk::Widget {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 11);
        let n = shell().status.now();
        let slider = |icon: &str, name: String, value: u32, icon_name: String, click: Option<fn()>, f: fn(u32)| {
            // The filled part is the value, and the sign lies on it.
            let line = gtk::Overlay::new();
            line.add_css_class("slide");
            let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 5.0);
            scale.set_hexpand(true);
            scale.set_value(f64::from(value));
            scale.update_property(&[Property::Label(&name)]);
            let b = iterum_ui::controls::icon_button(icon, &icon_name);
            b.add_css_class("flat");
            b.set_halign(gtk::Align::Start);
            b.set_valign(gtk::Align::Center);
            match click {
                Some(c) => drop(b.connect_clicked(move |_| c())),
                None => b.set_can_target(false),
            }
            crate::panel::mark(&line, "low", value < 12);
            let l = line.downgrade();
            scale.connect_value_changed(move |s| {
                if let Some(l) = l.upgrade() {
                    crate::panel::mark(&l, "low", s.value() < 12.0);
                }
                f(s.value().round() as u32);
            });
            line.set_child(Some(&scale));
            line.add_overlay(&b);
            column.append(&line);
            (b, scale)
        };
        // The arrow beside a slider opens the choice of devices.
        let arrow = |name: String, b: &gtk::Button| {
            let more = iterum_ui::controls::icon_button("go-next-symbolic", &name);
            let weak = Rc::downgrade(self);
            more.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.sound();
                }
            });
            more.add_css_class("flat");
            more.add_css_class("more");
            more.set_halign(gtk::Align::End);
            more.set_valign(gtk::Align::Center);
            if let Some(line) = b.parent().and_downcast::<gtk::Overlay>() {
                line.add_overlay(&more);
            }
        };
        let follow = |b: &gtk::Button, s: &gtk::Scale, f: fn(&Now) -> (&'static str, u32)| {
            let (b, scale) = (b.downgrade(), s.downgrade());
            shell().status.follow(move |n| {
                let (Some(b), Some(s)) = (b.upgrade(), scale.upgrade()) else { return false };
                let (icon, value) = f(n);
                b.set_icon_name(icon);
                if (s.value() - f64::from(value)).abs() > 1.0 && !s.state_flags().contains(gtk::StateFlags::ACTIVE) {
                    s.set_value(f64::from(value));
                }
                true
            });
        };
        if let Some(v) = n.brightness {
            slider("display-brightness-symbolic", tr("Brightness"), v, tr("Brightness"), None, |v| shell().status.set_brightness(v));
        }
        if n.has_sound {
            let (b, s) =
                slider(n.volume_icon(), tr("Volume"), n.volume, tr("Sound on or off"), Some(|| shell().status.toggle_mute(false)), |v| {
                    shell().status.set_volume(v)
                });
            arrow(tr("Choose speakers"), &b);
            follow(&b, &s, |n| (n.volume_icon(), n.volume));
        }
        if n.has_mic {
            let (b, s) = slider(
                n.mic_icon(),
                tr("Microphone"),
                n.mic_volume,
                tr("Microphone on or off"),
                Some(|| shell().status.toggle_mute(true)),
                |v| shell().status.set_mic_volume(v),
            );
            arrow(tr("Choose a microphone"), &b);
            follow(&b, &s, |n| (n.mic_icon(), n.mic_volume));
        }
        column.upcast()
    }

    // -- sound

    fn sound(self: &Rc<Self>) {
        let st = self.stack.clone();
        let page = crate::sound::page(move || st.set_visible_child_name("home"));
        if let Some(old) = self.stack.child_by_name("sound") {
            self.stack.remove(&old);
        }
        self.stack.add_named(&page, Some("sound"));
        self.stack.set_visible_child_name("sound");
    }

    // -- Wi-Fi

    fn networks(self: &Rc<Self>) {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let back = iterum_ui::controls::icon_button("go-previous-symbolic", &tr("Back"));
        let st = self.stack.clone();
        back.connect_clicked(move |_| st.set_visible_child_name("home"));
        head.append(&back);
        head.append(&heading(&tr("Wi-Fi networks")));
        page.append(&head);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.update_property(&[Property::Label(&tr("Wi-Fi networks"))]);
        let wait = gtk::Label::new(Some(&tr("Looking for networks…")));
        wait.add_css_class("muted");
        list.append(&wait);
        page.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .min_content_height(260)
                .max_content_height(420)
                .propagate_natural_height(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        );
        if let Some(old) = self.stack.child_by_name("wifi") {
            self.stack.remove(&old);
        }
        self.stack.add_named(&page, Some("wifi"));
        self.stack.set_visible_child_name("wifi");
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(scan).await.unwrap_or_default();
            list.remove_all();
            if found.is_empty() {
                list.append(&gtk::Label::new(Some(&tr("No networks found"))));
            }
            for w in found {
                list.append(&wifi_row(w));
            }
        });
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Wifi {
    name: String,
    strength: u32,
    locked: bool,
    active: bool,
}

/// Reads one line of `nmcli -t`, where `\:` stands for a colon in a name.
fn parse_wifi(line: &str) -> Option<Wifi> {
    let mut fields = vec![String::new()];
    let mut c = line.chars();
    while let Some(x) = c.next() {
        match x {
            '\\' => fields.last_mut()?.extend(c.next()),
            ':' => fields.push(String::new()),
            x => fields.last_mut()?.push(x),
        }
    }
    let [active, strength, security, name] = fields.as_slice() else { return None };
    (!name.is_empty()).then(|| Wifi {
        name: name.clone(),
        strength: strength.parse().unwrap_or(0),
        locked: !security.is_empty() && security != "--",
        active: active == "*",
    })
}

fn scan() -> Vec<Wifi> {
    let out =
        Command::new("nmcli").args(["-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list", "--rescan", "auto"]).output();
    let Ok(out) = out else { return vec![] };
    let mut all: Vec<Wifi> = Vec::new();
    for w in String::from_utf8_lossy(&out.stdout).lines().filter_map(parse_wifi) {
        // One network often has several transmitters.
        match all.iter_mut().find(|a| a.name == w.name) {
            Some(a) => {
                a.strength = a.strength.max(w.strength);
                a.active |= w.active;
            }
            None => all.push(w),
        }
    }
    all.sort_by_key(|w| (!w.active, std::cmp::Reverse(w.strength)));
    all
}

fn wifi_row(w: Wifi) -> gtk::Widget {
    let n = Now { network: Network::Wifi(String::new(), w.strength), ..Now::default() };
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    line.append(&gtk::Image::from_icon_name(n.network_icon()));
    line.append(&gtk::Label::builder().label(&w.name).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
    if w.locked {
        line.append(&gtk::Image::from_icon_name("network-wireless-encrypted-symbolic"));
    }
    let b = gtk::Button::with_label(&if w.active { tr("Disconnect") } else { tr("Connect") });
    b.update_property(&[Property::Label(&format!("{}: {}", b.label().unwrap_or_default(), w.name))]);
    line.append(&b);
    column.append(&line);
    let entry = gtk::PasswordEntry::builder().show_peek_icon(true).visible(false).placeholder_text(tr("Password")).build();
    entry.update_property(&[Property::Label(&format!("{} {}", tr("Password for"), w.name))]);
    column.append(&entry);
    let words = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    column.append(&words);

    let connect = {
        let (w, entry, words, b) = (w.clone(), entry.clone(), words.clone(), b.clone());
        Rc::new(move || {
            let (w, entry, words, b) = (w.clone(), entry.clone(), words.clone(), b.clone());
            b.set_sensitive(false);
            words.set_visible(true);
            words.remove_css_class("bad");
            words.set_label(&tr("Connecting…"));
            glib::spawn_future_local(async move {
                let (name, password) = (w.name.clone(), entry.text().to_string());
                let r = gio::spawn_blocking(move || join(&name, &password)).await.unwrap_or(Err(String::new()));
                b.set_sensitive(true);
                match r {
                    Ok(()) => {
                        words.set_label(&tr("Connected"));
                        entry.set_visible(false);
                    }
                    Err(e) => {
                        // Usually it only needs the password.
                        let ask = w.locked && !entry.is_visible();
                        entry.set_visible(w.locked);
                        words.set_visible(!ask);
                        words.add_css_class("bad");
                        words.set_label(&if e.contains("Secrets") || e.contains("secrets") { tr("The password isn't right.") } else { e });
                        entry.grab_focus();
                    }
                }
                shell().status.read_soon();
            });
        })
    };
    let (c, w2) = (connect.clone(), w.clone());
    b.connect_clicked(move |_| {
        if w2.active {
            let mut c = Command::new("nmcli");
            c.args(["connection", "down", "id", &w2.name]);
            crate::apps::spawn(c);
            shell().status.read_soon();
        } else {
            c();
        }
    });
    entry.connect_activate(move |_| connect());
    column.upcast()
}

/// Joins a network. The password goes in through standard input, so other users
/// of this PC can't read it from the list of programs.
fn join(name: &str, password: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut c = Command::new("nmcli");
    c.env("LC_ALL", "C")
        .args(["--wait", "25", "--ask", "device", "wifi", "connect", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if let Some(mut i) = child.stdin.take() {
        let _ = writeln!(i, "{password}");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim_start_matches("Error: ").trim().to_string()) }
}

pub fn music(title: &str, artist: &str, playing: bool) -> gtk::Widget {
    use iterum_components::Action;
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    line.add_css_class("now");
    let cover = shell().status.now().music.and_then(|m| m.cover);
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .width_request(46)
        .height_request(46)
        .overflow(gtk::Overflow::Hidden)
        .valign(gtk::Align::Center)
        .build();
    picture.add_css_class("cover");
    match cover.and_then(|c| gio::File::for_uri(&c).path()) {
        Some(p) => picture.set_filename(Some(p)),
        None => picture.set_visible(false),
    }
    line.append(&picture);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    for (t, class) in [(title, "tile-name"), (artist, "tile-state")] {
        let l = gtk::Label::builder().label(t).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
        l.add_css_class(class);
        words.append(&l);
    }
    line.append(&words);
    for (icon, name, a) in [
        (if playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" }, tr("Play or pause"), Action::MediaPlay),
        ("media-skip-forward-symbolic", tr("Next track"), Action::MediaNext),
    ] {
        let b = iterum_ui::controls::icon_button(icon, &name);
        b.add_css_class("flat");
        b.set_valign(gtk::Align::Center);
        b.connect_clicked(move |b| {
            shell().status.media(a);
            if a == Action::MediaPlay {
                let now = b.icon_name().unwrap_or_default();
                b.set_icon_name(if now.contains("pause") { "media-playback-start-symbolic" } else { "media-playback-pause-symbolic" });
            }
        });
        line.append(&b);
    }
    line.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks_with_strange_names() {
        assert_eq!(parse_wifi("*:82:WPA2:Home"), Some(Wifi { name: "Home".into(), strength: 82, locked: true, active: true }));
        assert_eq!(parse_wifi(r" :40::Caf\: free\\open").unwrap().name, r"Caf: free\open");
        assert!(!parse_wifi(" :40::Open").unwrap().locked);
        assert_eq!(parse_wifi(" :40:WPA2:"), None, "hidden networks have no name");
        assert_eq!(parse_wifi("rubbish"), None);
    }
}
