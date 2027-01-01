// SPDX-License-Identifier: GPL-3.0-or-later
//! Sound, network, battery, brightness and music: what they are now, and changing them.

use std::cell::{Cell, RefCell};
use std::process::Stdio;
use std::rc::Rc;

use gtk::{gio, glib, prelude::*};
use iterum_components::Action;
use iterum_system::sound::{Sound, Way};

use crate::{apps, shell};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    /// 0 to 150.
    pub volume: u32,
    pub muted: bool,
    pub mic_muted: bool,
    pub has_sound: bool,
    pub mic_volume: u32,
    pub has_mic: bool,
    /// The speaker in use, as the sound system numbers it.
    pub output: u32,
    /// Whether that is several outputs joined. Taking them apart isn't unplugging.
    pub joined: bool,
    /// 0 to 100. `None` on PCs without a screen that can be dimmed.
    pub brightness: Option<u32>,
    pub network: Network,
    pub wifi_on: bool,
    pub has_wifi: bool,
    pub bluetooth_on: bool,
    pub has_bluetooth: bool,
    /// How many devices are connected.
    pub bluetooth_devices: u32,
    pub battery: Option<Battery>,
    pub saver: Option<bool>,
    pub music: Option<Music>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Network {
    #[default]
    None,
    Wired,
    /// Name and strength from 0 to 100.
    Wifi(String, u32),
    Connecting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battery {
    pub percent: u32,
    pub charging: bool,
    pub minutes_left: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Music {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Where the picture of the album is.
    pub cover: Option<String>,
    player: String,
}

/// Says whether it wants to hear about the next change too.
type Listener = Rc<dyn Fn(&Now) -> bool>;

#[derive(Default)]
pub struct Status {
    now: RefCell<Now>,
    listeners: RefCell<Vec<Listener>>,
    sound_listeners: RefCell<Vec<Rc<dyn Fn() -> bool>>>,
    sound_waits: Cell<bool>,
    started: Cell<bool>,
    waiting: Cell<bool>,
    /// The output used until a moment ago. When a headset is unplugged, the sound system may
    /// name the new output before it says that the old one is gone.
    output_before: Cell<Option<(u32, bool, std::time::Instant)>>,
    signals: RefCell<Vec<gio::SignalSubscription>>,
}

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";

fn quiet(program: &str, args: &[&str]) {
    let mut c = iterum_ui::alone::command(program);
    c.args(args).stdout(Stdio::null()).stderr(Stdio::null());
    apps::spawn(c);
}

fn property(bus: &gio::DBusConnection, name: &str, path: &str, interface: &str, key: &str) -> Option<glib::Variant> {
    let args = (interface, key).to_variant();
    let r = bus
        .call_sync(
            Some(name),
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&args),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            400,
            gio::Cancellable::NONE,
        )
        .ok()?;
    r.child_value(0).as_variant()
}

fn set_property(name: &str, path: &str, interface: &str, key: &str, value: &glib::Variant) {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else { return };
    let args = glib::Variant::tuple_from_iter([interface.to_variant(), key.to_variant(), glib::Variant::from_variant(value)]);
    bus.call(
        Some(name),
        path,
        "org.freedesktop.DBus.Properties",
        "Set",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
        |r| {
            if let Err(e) = r {
                eprintln!("This can't be changed: {e}");
            }
        },
    );
}

fn backlight() -> Option<(String, u32, u32)> {
    let folder = std::fs::read_dir("/sys/class/backlight").ok()?.filter_map(Result::ok).next()?;
    let number = |n: &str| std::fs::read_to_string(folder.path().join(n)).ok()?.trim().parse::<u32>().ok();
    Some((folder.file_name().to_string_lossy().into_owned(), number("brightness")?, number("max_brightness")?.max(1)))
}

impl Now {
    /// Everything, asked from the services. Runs in a thread because some of them are slow.
    fn read() -> Self {
        let mut n = Self::default();
        let devices = Sound::devices().unwrap_or_default();
        let standard = |way| devices.iter().find(|d| d.way == way && d.standard).cloned();
        if let Some(d) = standard(Way::Output) {
            (n.volume, n.muted, n.has_sound, n.output) = (d.volume, d.muted, true, d.serial);
            n.joined = iterum_system::sound::is_together(&d);
        }
        if let Some(d) = standard(Way::Input) {
            (n.mic_volume, n.mic_muted, n.has_mic) = (d.volume, d.muted, true);
        }
        n.brightness = backlight().map(|(_, now, max)| (f64::from(now) * 100.0 / f64::from(max)).round() as u32);
        let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else { return n };
        let nm = |k: &str| property(&bus, NM, NM_PATH, NM, k);
        n.wifi_on = nm("WirelessEnabled").and_then(|v| v.get()).unwrap_or(false);
        let devices: Vec<glib::variant::ObjectPath> = nm("Devices").and_then(|v| v.get()).unwrap_or_default();
        n.has_wifi = devices.iter().any(|d| {
            property(&bus, NM, d.as_str(), "org.freedesktop.NetworkManager.Device", "DeviceType").and_then(|v| v.get::<u32>()) == Some(2)
        });
        let state: u32 = nm("State").and_then(|v| v.get()).unwrap_or(0);
        let primary: Option<glib::variant::ObjectPath> = nm("PrimaryConnection").and_then(|v| v.get());
        n.network = match state {
            40 => Network::Connecting,
            50.. => {
                let active = |k: &str| {
                    primary.as_ref().and_then(|p| property(&bus, NM, p.as_str(), "org.freedesktop.NetworkManager.Connection.Active", k))
                };
                let kind: String = active("Type").and_then(|v| v.get()).unwrap_or_default();
                if kind == "802-11-wireless" {
                    let name: String = active("Id").and_then(|v| v.get()).unwrap_or_default();
                    let ap: Option<glib::variant::ObjectPath> = active("SpecificObject").and_then(|v| v.get());
                    let strength = ap
                        .and_then(|a| property(&bus, NM, a.as_str(), "org.freedesktop.NetworkManager.AccessPoint", "Strength"))
                        .and_then(|v| v.get::<u8>())
                        .unwrap_or(0);
                    Network::Wifi(name, u32::from(strength))
                } else {
                    Network::Wired
                }
            }
            _ => Network::None,
        };
        let bt = property(&bus, "org.bluez", "/org/bluez/hci0", "org.bluez.Adapter1", "Powered").and_then(|v| v.get::<bool>());
        (n.has_bluetooth, n.bluetooth_on) = (bt.is_some(), bt == Some(true));
        n.bluetooth_devices = if n.bluetooth_on { bluetooth_devices() } else { 0 };
        let up = |k: &str| {
            property(&bus, "org.freedesktop.UPower", "/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device", k)
        };
        if up("IsPresent").and_then(|v| v.get::<bool>()) == Some(true) {
            let state: u32 = up("State").and_then(|v| v.get()).unwrap_or(0);
            let seconds: i64 = up("TimeToEmpty").and_then(|v| v.get()).unwrap_or(0);
            n.battery = Some(Battery {
                percent: up("Percentage").and_then(|v| v.get::<f64>()).unwrap_or(0.0).round() as u32,
                charging: matches!(state, 1 | 4 | 5),
                minutes_left: (seconds / 60) as u32,
            });
        }
        n.saver = property(
            &bus,
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
        )
        .and_then(|v| v.get::<String>())
        .map(|p| p == "power-saver");
        n.music = music();
        n
    }

    pub fn volume_icon(&self) -> &'static str {
        match self.volume {
            _ if self.muted || !self.has_sound => "audio-volume-muted-symbolic",
            0 => "audio-volume-muted-symbolic",
            1..=33 => "audio-volume-low-symbolic",
            34..=66 => "audio-volume-medium-symbolic",
            _ => "audio-volume-high-symbolic",
        }
    }

    pub fn mic_icon(&self) -> &'static str {
        if self.mic_muted || !self.has_mic { "microphone-disabled-symbolic" } else { "audio-input-microphone-symbolic" }
    }

    pub fn network_icon(&self) -> &'static str {
        match &self.network {
            Network::None => "network-offline-symbolic",
            Network::Wired => "network-wired-symbolic",
            Network::Connecting => "network-wireless-acquiring-symbolic",
            Network::Wifi(_, s) => match s {
                0..=25 => "network-wireless-signal-weak-symbolic",
                26..=50 => "network-wireless-signal-ok-symbolic",
                51..=75 => "network-wireless-signal-good-symbolic",
                _ => "network-wireless-signal-excellent-symbolic",
            },
        }
    }

    pub fn battery_icon(&self) -> Option<String> {
        self.battery.as_ref().map(|b| {
            let level = b.percent / 10 * 10;
            format!("battery-level-{level}{}-symbolic", if b.charging { "-charging" } else { "" })
        })
    }
}

fn session() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}

/// How many Bluetooth devices are connected now.
fn bluetooth_devices() -> u32 {
    let count = || {
        let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()?;
        let all = bus
            .call_sync(
                Some("org.bluez"),
                "/",
                "org.freedesktop.DBus.ObjectManager",
                "GetManagedObjects",
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                400,
                gio::Cancellable::NONE,
            )
            .ok()?;
        let on = all.child_value(0).iter().filter(|o| {
            o.child_value(1).iter().any(|i| {
                i.child_value(0).str() == Some("org.bluez.Device1")
                    && glib::VariantDict::new(Some(&i.child_value(1))).lookup::<bool>("Connected").ok().flatten() == Some(true)
            })
        });
        Some(on.count() as u32)
    };
    count().unwrap_or(0)
}

fn music() -> Option<Music> {
    let bus = session()?;
    let names = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            None,
            gio::DBusCallFlags::NONE,
            400,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let names: Vec<String> = names.child_value(0).get()?;
    let players = names.into_iter().filter(|n| n.starts_with("org.mpris.MediaPlayer2."));
    let read = |player: String| {
        let get = |k: &str| property(&bus, &player, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", k);
        let meta = glib::VariantDict::new(get("Metadata").as_ref());
        let artist = meta.lookup_value("xesam:artist", None).and_then(|v| v.get::<Vec<String>>()).unwrap_or_default().join(", ");
        let title = meta.lookup::<String>("xesam:title").ok().flatten().filter(|t| !t.is_empty())?;
        let playing = get("PlaybackStatus").and_then(|v| v.get::<String>()).is_some_and(|s| s == "Playing");
        let cover = meta.lookup::<String>("mpris:artUrl").ok().flatten().filter(|u| u.starts_with("file://"));
        Some(Music { title, artist, playing, cover, player: player.clone() })
    };
    let all: Vec<Music> = players.filter_map(read).collect();
    all.iter().find(|m| m.playing).or(all.first()).cloned()
}

impl Status {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn now(&self) -> Now {
        self.now.borrow().clone()
    }

    /// Runs `f` now and after every change, until it says `false`.
    pub fn follow(&self, f: impl Fn(&Now) -> bool + 'static) {
        let now = self.now();
        if f(&now) {
            self.listeners.borrow_mut().push(Rc::new(f));
        }
    }

    /// The same for every change of a device or of a program that plays or records.
    pub fn follow_sound_changes(&self, f: impl Fn() -> bool + 'static) {
        self.sound_listeners.borrow_mut().push(Rc::new(f));
    }

    /// Tells it once, however many changes come together.
    pub fn sound_changed(self: &Rc<Self>) {
        if self.sound_waits.replace(true) {
            return;
        }
        let me = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            me.sound_waits.set(false);
            let all = me.sound_listeners.take();
            let still: Vec<_> = all.into_iter().filter(|l| l()).collect();
            me.sound_listeners.borrow_mut().splice(0..0, still);
        });
    }

    fn set(&self, n: Now) {
        if *self.now.borrow() == n {
            return;
        }
        let before = self.now.replace(n.clone());
        if before.output != n.output {
            self.output_before.set(Some((before.output, before.joined, std::time::Instant::now())));
        }
        let all = self.listeners.take();
        let still: Vec<_> = all.into_iter().filter(|l| l(&n)).collect();
        self.listeners.borrow_mut().splice(0..0, still);
    }

    pub fn start(self: &Rc<Self>) {
        if self.started.replace(true) {
            return;
        }
        self.read_soon();
        // Services tell when something changes. The sound system does it through its own tool.
        for (bus, name) in [
            (gio::BusType::System, NM),
            (gio::BusType::System, "org.freedesktop.UPower"),
            (gio::BusType::System, "org.bluez"),
            (gio::BusType::System, "org.freedesktop.UPower.PowerProfiles"),
        ] {
            let me = self.clone();
            if let Ok(c) = gio::bus_get_sync(bus, gio::Cancellable::NONE) {
                let s = c.subscribe_to_signal(
                    Some(name),
                    Some("org.freedesktop.DBus.Properties"),
                    Some("PropertiesChanged"),
                    None,
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |_| me.read_soon(),
                );
                self.signals.borrow_mut().push(s);
            }
        }
        if let Some(c) = session() {
            let me = self.clone();
            let s = c.subscribe_to_signal(
                None,
                Some("org.freedesktop.DBus.Properties"),
                Some("PropertiesChanged"),
                Some("/org/mpris/MediaPlayer2"),
                None,
                gio::DBusSignalFlags::NONE,
                move |_| me.read_soon(),
            );
            self.signals.borrow_mut().push(s);
        }
        // Lock before the PC sleeps, also when something else than the desktop asked for it.
        if let Ok(c) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) {
            let s = c.subscribe_to_signal(
                Some("org.freedesktop.login1"),
                Some("org.freedesktop.login1.Manager"),
                Some("PrepareForSleep"),
                None,
                None,
                gio::DBusSignalFlags::NONE,
                |signal| {
                    if signal.parameters.child_value(0).get() == Some(true) {
                        crate::shell().desk.do_to("lock", "");
                    }
                },
            );
            self.signals.borrow_mut().push(s);
        }
        self.follow_sound();
    }

    fn follow_sound(self: &Rc<Self>) {
        let mut c = iterum_ui::alone::command("pactl");
        c.arg("subscribe").env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let me = Rc::downgrade(self);
        let again = move || {
            // The sound system may start after the shell, or restart.
            let me = me.clone();
            glib::timeout_add_seconds_local_once(5, move || {
                if let Some(m) = me.upgrade() {
                    m.follow_sound();
                }
            });
        };
        let Ok(mut child) = c.spawn() else { return again() };
        let Some(out) = child.stdout.take() else { return again() };
        let (tell, told) = async_pipe();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(e) = SoundEvent::parse(&line) {
                    tell(e);
                }
            }
            let _ = child.wait();
            tell(SoundEvent::End);
        });
        let me = self.clone();
        self.read_soon();
        self.sound_changed();
        glib::spawn_future_local(async move {
            while let Some(e) = told.next().await {
                match e {
                    SoundEvent::End => {
                        again();
                        break;
                    }
                    // Else a speaker would go on with what was only meant for the headphones.
                    SoundEvent::Gone(n) if n != 0 && me.lost_output(n) => {
                        if shell().live.get::<iterum_components::Sound>().pause_when_unplugged {
                            me.pause();
                        }
                        me.read_soon();
                    }
                    SoundEvent::Program => {}
                    SoundEvent::Device | SoundEvent::Gone(_) => me.read_soon(),
                }
                me.sound_changed();
            }
        });
    }

    /// Whether the device that went is the one in use, or was a moment ago.
    fn lost_output(&self, n: u32) -> bool {
        let now = self.now.borrow();
        (now.output == n && !now.joined)
            || self
                .output_before
                .get()
                .is_some_and(|(o, joined, when)| o == n && !joined && when.elapsed() < std::time::Duration::from_secs(2))
    }

    /// Reads everything again, once, however many reasons there are.
    pub fn read_soon(self: &Rc<Self>) {
        if self.waiting.replace(true) {
            return;
        }
        let me = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
            me.waiting.set(false);
            glib::spawn_future_local(async move {
                if let Ok(n) = gio::spawn_blocking(Now::read).await {
                    me.set(n);
                }
            });
        });
    }

    pub fn set_mic_volume(self: &Rc<Self>, percent: u32) {
        let percent = percent.min(100);
        quiet("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &format!("{percent}%")]);
        let mut n = self.now();
        n.mic_volume = percent;
        self.set(n);
    }

    pub fn set_volume(self: &Rc<Self>, percent: u32) {
        let percent = percent.min(100);
        quiet("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &format!("{percent}%")]);
        let mut n = self.now();
        n.volume = percent;
        if n.muted && percent > 0 {
            quiet("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "0"]);
            n.muted = false;
        }
        self.set(n);
    }

    pub fn change_volume(self: &Rc<Self>, by: i32) {
        self.set_volume((self.now().volume as i32 + by).clamp(0, 100) as u32);
        let n = self.now();
        shell().small.show_level(n.volume_icon(), n.volume);
    }

    pub fn toggle_mute(self: &Rc<Self>, microphone: bool) {
        if microphone {
            quiet("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]);
        } else {
            quiet("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]);
        }
        let mut n = self.now();
        let (icon, level) = if microphone {
            n.mic_muted = !n.mic_muted;
            (n.mic_icon(), if n.mic_muted { 0 } else { 100 })
        } else {
            n.muted = !n.muted;
            (n.volume_icon(), if n.muted { 0 } else { n.volume })
        };
        self.set(n);
        shell().small.show_level(icon, level);
    }

    pub fn set_brightness(self: &Rc<Self>, percent: u32) {
        let Some((name, _, max)) = backlight() else { return };
        // Never quite dark, or nobody could turn it up again.
        let value = (f64::from(max) * f64::from(percent.clamp(1, 100)) / 100.0).round() as u32;
        if let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) {
            // logind lets the person at the PC do this without being an administrator.
            bus.call(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
                "SetBrightness",
                Some(&("backlight", name.as_str(), value).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                1000,
                gio::Cancellable::NONE,
                |r| {
                    if let Err(e) = r {
                        eprintln!("The brightness can't be changed: {e}");
                    }
                },
            );
        }
        let mut n = self.now();
        n.brightness = Some(percent.clamp(1, 100));
        self.set(n);
    }

    pub fn change_brightness(self: &Rc<Self>, by: i32) {
        if let Some(b) = self.now().brightness {
            let to = (b as i32 + by).clamp(1, 100) as u32;
            self.set_brightness(to);
            shell().small.show_level("display-brightness-symbolic", to);
        }
    }

    pub fn set_wifi(&self, on: bool) {
        set_property(NM, NM_PATH, NM, "WirelessEnabled", &on.to_variant());
    }

    pub fn set_bluetooth(&self, on: bool) {
        set_property("org.bluez", "/org/bluez/hci0", "org.bluez.Adapter1", "Powered", &on.to_variant());
    }

    pub fn set_saver(&self, on: bool) {
        let profile = if on { "power-saver" } else { "balanced" };
        set_property(
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
            &profile.to_variant(),
        );
    }

    pub fn media(&self, action: Action) {
        self.player(match action {
            Action::MediaNext => "Next",
            Action::MediaPrevious => "Previous",
            _ => "PlayPause",
        });
    }

    fn pause(&self) {
        // Asks again who plays, because it may have started a moment ago.
        glib::spawn_future_local(async {
            if let Ok(Some(m)) = gio::spawn_blocking(music).await {
                tell_player(&m.player, "Pause");
            }
        });
    }

    fn player(&self, method: &str) {
        if let Some(m) = &self.now.borrow().music {
            tell_player(&m.player, method);
        }
    }
}

fn tell_player(name: &str, method: &str) {
    if let Some(bus) = session() {
        bus.call(
            Some(name),
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            method,
            None,
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            |_| {},
        );
    }
}

/// What `pactl subscribe` tells.
#[derive(Debug, PartialEq)]
enum SoundEvent {
    Device,
    /// A speaker is no longer there.
    Gone(u32),
    /// A program began or stopped playing, or changed.
    Program,
    End,
}

impl SoundEvent {
    /// Reads "Event 'remove' on sink #53".
    fn parse(line: &str) -> Option<Self> {
        let (event, rest) = line.strip_prefix("Event '")?.split_once("' on ")?;
        let (kind, number) = rest.split_once(" #").unwrap_or((rest, ""));
        match kind {
            "sink" if event == "remove" => Some(Self::Gone(number.parse().ok()?)),
            "sink" | "source" | "server" | "card" => Some(Self::Device),
            "sink-input" | "source-output" => Some(Self::Program),
            _ => None,
        }
    }
}

/// Sends values from a thread to the main loop.
pub fn async_pipe<T: Send + 'static>() -> (impl Fn(T) + Send + 'static, Receiver<T>) {
    let shared = std::sync::Arc::new(std::sync::Mutex::new((std::collections::VecDeque::new(), None::<std::task::Waker>)));
    let sender = shared.clone();
    let send = move |v| {
        let waker = {
            let mut s = sender.lock().expect("not poisoned");
            s.0.push_back(v);
            s.1.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    };
    (send, Receiver(shared))
}

type Queue<T> = std::sync::Arc<std::sync::Mutex<(std::collections::VecDeque<T>, Option<std::task::Waker>)>>;

pub struct Receiver<T>(Queue<T>);

impl<T> Receiver<T> {
    pub async fn next(&self) -> Option<T> {
        std::future::poll_fn(|cx| {
            let mut s = self.0.lock().expect("not poisoned");
            match s.0.pop_front() {
                Some(v) => std::task::Poll::Ready(Some(v)),
                None => {
                    s.1 = Some(cx.waker().clone());
                    std::task::Poll::Pending
                }
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_events() {
        let p = SoundEvent::parse;
        assert_eq!(p("Event 'remove' on sink #53"), Some(SoundEvent::Gone(53)));
        assert_eq!(p("Event 'change' on sink #53"), Some(SoundEvent::Device));
        assert_eq!(p("Event 'new' on source #5"), Some(SoundEvent::Device));
        assert_eq!(p("Event 'change' on server"), Some(SoundEvent::Device));
        assert_eq!(p("Event 'remove' on sink-input #53"), Some(SoundEvent::Program));
        assert_eq!(p("Event 'new' on client #9"), None);
        assert_eq!(p("rubbish"), None);
    }

    #[test]
    fn icons() {
        let mut n = Now { volume: 50, has_sound: true, ..Now::default() };
        assert_eq!(n.volume_icon(), "audio-volume-medium-symbolic");
        n.muted = true;
        assert_eq!(n.volume_icon(), "audio-volume-muted-symbolic");
        n.battery = Some(Battery { percent: 100, charging: true, minutes_left: 0 });
        assert_eq!(n.battery_icon().as_deref(), Some("battery-level-100-charging-symbolic"));
        n.network = Network::Wifi("Home".into(), 60);
        assert_eq!(n.network_icon(), "network-wireless-signal-good-symbolic");
    }
}
