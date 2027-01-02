// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds, pairs, connects and forgets Bluetooth devices, through BlueZ (SPEC section 4, "Devices and
//! everyday settings"). Settings and `iterumctl bluetooth` both use this.
#![cfg(unix)]

pub mod files;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gio::glib::{self, variant::ToVariant};
use serde::Serialize;

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OURS: &str = "/org/iterum/bluetooth";
/// Pairing waits for a person, who may have to look for the keyboard first.
const PATIENCE: i32 = 60_000;

const AGENT: &str = r#"<node><interface name="org.bluez.Agent1">
<method name="Release"/><method name="Cancel"/>
<method name="RequestPinCode"><arg type="o"/><arg type="s" direction="out"/></method>
<method name="DisplayPinCode"><arg type="o"/><arg type="s"/></method>
<method name="RequestPasskey"><arg type="o"/><arg type="u" direction="out"/></method>
<method name="DisplayPasskey"><arg type="o"/><arg type="u"/><arg type="q"/></method>
<method name="RequestConfirmation"><arg type="o"/><arg type="u"/></method>
<method name="RequestAuthorization"><arg type="o"/></method>
<method name="AuthorizeService"><arg type="o"/><arg type="s"/></method>
</interface></node>"#;

/// The radio of this PC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Radio {
    #[serde(skip)]
    path: String,
    /// What others see.
    pub name: String,
    pub on: bool,
    pub finding: bool,
    /// Others can find this PC.
    pub visible: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Device {
    #[serde(skip)]
    path: String,
    pub address: String,
    pub name: String,
    /// Such as `audio-headset` or `input-keyboard`.
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    /// In percent, when it says so.
    pub battery: Option<u8>,
    /// It has told its name, and not only its address.
    pub named: bool,
    /// How near it is. Closer to 0 is nearer.
    pub signal: Option<i16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct State {
    /// `None` when this PC has no Bluetooth.
    pub radio: Option<Radio>,
    /// Paired ones first, then by how near they are.
    pub devices: Vec<Device>,
}

/// What a device wants to know while it is paired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// Both show the same number?
    Same(u32),
    /// Type this on the device and press Enter there.
    TypeThere(String),
    /// Its code, which is on its label or in its manual.
    Code,
    /// It is allowed at all?
    Allow,
    /// Nothing is asked any more.
    Over,
}

/// Sends the answer back. `None` is no. For a code it is the code, for yes anything.
pub type Answer = Box<dyn FnOnce(Option<String>)>;
type Ask = Rc<dyn Fn(String, Question, Answer)>;

pub type Done<T = ()> = Result<T, String>;

thread_local! {
    /// Who answers the questions of devices now. One for the whole program: there is one place on the bus for them, and a
    /// page that was closed and opened again would else leave it to the page that is gone.
    static ASK: RefCell<Option<Ask>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Bluetooth {
    bus: gio::DBusConnection,
}

fn words(e: &glib::Error) -> String {
    let name = gio::DBusError::remote_error(e).unwrap_or_default();
    match name.strip_prefix("org.bluez.Error.").unwrap_or("") {
        "AuthenticationFailed" | "AuthenticationRejected" => "The code wasn't right, or the device said no.".into(),
        "AuthenticationCanceled" => "Stopped.".into(),
        "AuthenticationTimeout" => "The device didn't answer in time.".into(),
        "ConnectionAttemptFailed" => "The device can't be reached. Is it on, near, and ready for pairing?".into(),
        "AlreadyExists" => "It is already paired.".into(),
        "NotReady" => "Bluetooth is off.".into(),
        _ if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") => "The Bluetooth service isn't running.".into(),
        _ => {
            let mut e = e.clone();
            gio::DBusError::strip_remote_error(&mut e);
            // Such as "br-connection-page-timeout".
            if e.message().contains("page-timeout") || e.message().contains("Host is down") {
                "The device can't be reached. Is it on and near?".into()
            } else {
                e.message().to_string()
            }
        }
    }
}

impl Bluetooth {
    pub async fn connect() -> Done<Self> {
        let bus = gio::bus_get_future(gio::BusType::System).await.map_err(|e| words(&e))?;
        Ok(Self { bus })
    }

    async fn call(&self, path: &str, interface: &str, method: &str, args: Option<glib::Variant>, wait: i32) -> Done<glib::Variant> {
        self.bus
            .call_future(Some(BLUEZ), path, interface, method, args.as_ref(), None, gio::DBusCallFlags::NONE, wait)
            .await
            .map_err(|e| words(&e))
    }

    async fn set(&self, path: &str, interface: &str, name: &str, value: &impl ToVariant) -> Done {
        let args =
            glib::Variant::tuple_from_iter([interface.to_variant(), name.to_variant(), glib::Variant::from_variant(&value.to_variant())]);
        self.call(path, PROPERTIES, "Set", Some(args), 10_000).await.map(|_| ())
    }

    pub async fn read(&self) -> Done<State> {
        let all = self.call("/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None, 5000).await?;
        Ok(understand(&all.child_value(0)))
    }

    async fn radio(&self) -> Done<Radio> {
        self.read().await?.radio.ok_or_else(|| "This PC has no Bluetooth.".into())
    }

    pub async fn switch(&self, on: bool) -> Done {
        let r = self.radio().await?;
        self.set(&r.path, ADAPTER, "Powered", &on).await
    }

    /// Whether others can find this PC. BlueZ ends it by itself after three minutes.
    pub async fn show_this(&self, on: bool) -> Done {
        let r = self.radio().await?;
        self.set(&r.path, ADAPTER, "Discoverable", &on).await
    }

    /// Looks for new devices, until it is told to stop or this program ends.
    pub async fn find(&self, on: bool) -> Done {
        let r = self.radio().await?;
        if r.finding == on {
            return Ok(());
        }
        self.call(&r.path, ADAPTER, if on { "StartDiscovery" } else { "StopDiscovery" }, None, 10_000).await.map(|_| ())
    }

    pub async fn join(&self, d: &Device) -> Done {
        if d.paired {
            return self.call(&d.path, DEVICE, "Connect", None, PATIENCE).await.map(|_| ());
        }
        self.call(&d.path, DEVICE, "Pair", None, PATIENCE).await?;
        // From now on it may connect by itself, such as a keyboard that is switched on.
        self.set(&d.path, DEVICE, "Trusted", &true).await?;
        // Some connect while they are paired, and then this fails for no reason.
        let _ = self.call(&d.path, DEVICE, "Connect", None, PATIENCE).await;
        Ok(())
    }

    pub async fn leave(&self, d: &Device) -> Done {
        self.call(&d.path, DEVICE, "Disconnect", None, 20_000).await.map(|_| ())
    }

    pub async fn stop_pairing(&self, d: &Device) -> Done {
        self.call(&d.path, DEVICE, "CancelPairing", None, 5000).await.map(|_| ())
    }

    pub async fn forget(&self, d: &Device) -> Done {
        let r = self.radio().await?;
        let path = glib::variant::ObjectPath::try_from(d.path.clone()).map_err(|e| e.to_string())?;
        self.call(&r.path, ADAPTER, "RemoveDevice", Some((path,).to_variant()), 10_000).await.map(|_| ())
    }

    /// An empty name gives back its own one.
    pub async fn rename(&self, d: &Device, name: &str) -> Done {
        self.set(&d.path, DEVICE, "Alias", &name.trim()).await
    }

    pub async fn rename_this(&self, name: &str) -> Done {
        let r = self.radio().await?;
        self.set(&r.path, ADAPTER, "Alias", &name.trim()).await
    }

    /// Calls `f` whenever something changes, as long as the result is kept.
    pub fn watch(&self, f: impl Fn() + 'static) -> Vec<gio::SignalSubscription> {
        let f = Rc::new(f);
        [
            (PROPERTIES, "PropertiesChanged"),
            ("org.freedesktop.DBus.ObjectManager", "InterfacesAdded"),
            ("org.freedesktop.DBus.ObjectManager", "InterfacesRemoved"),
        ]
        .into_iter()
        .map(|(interface, name)| {
            let f = f.clone();
            self.bus.subscribe_to_signal(Some(BLUEZ), Some(interface), Some(name), None, None, gio::DBusSignalFlags::NONE, move |_| f())
        })
        .collect()
    }

    /// Questions of devices go to `ask` from now on, with the name of the device.
    pub async fn answer_with(&self, ask: impl Fn(String, Question, Answer) + 'static) -> Done {
        let first = ASK.replace(Some(Rc::new(ask))).is_none();
        if first {
            let info = gio::DBusNodeInfo::for_xml(AGENT).ok().and_then(|n| n.lookup_interface("org.bluez.Agent1")).ok_or("no agent")?;
            let me = self.clone();
            self.bus
                .register_object(OURS, &info)
                .method_call(move |_, _, _, _, method, args, call| me.asked(method, &args, call))
                .build()
                .map_err(|e| e.message().to_string())?;
        }
        let path = glib::variant::ObjectPath::try_from(OURS).map_err(|e| e.to_string())?;
        let args = (path.clone(), "KeyboardDisplay").to_variant();
        let manager = "org.bluez.AgentManager1";
        self.call("/org/bluez", manager, "RegisterAgent", Some(args), 5000).await?;
        self.call("/org/bluez", manager, "RequestDefaultAgent", Some((path,).to_variant()), 5000).await.map(|_| ())
    }

    fn asked(&self, method: &str, args: &glib::Variant, call: gio::DBusMethodInvocation) {
        let ask = ASK.with_borrow(Clone::clone);
        let Some(ask) = ask else {
            refuse(call);
            return;
        };
        let number = |i: usize| args.child_value(i).get::<u32>().unwrap_or(0);
        let path = if args.n_children() > 0 { args.child_value(0).str().unwrap_or("").to_string() } else { String::new() };
        let question = match method {
            "Release" | "Cancel" => Question::Over,
            "RequestPinCode" | "RequestPasskey" => Question::Code,
            "DisplayPinCode" => Question::TypeThere(args.child_value(1).str().unwrap_or("").into()),
            "DisplayPasskey" => Question::TypeThere(format!("{:06}", number(1))),
            "RequestConfirmation" => Question::Same(number(1)),
            _ => Question::Allow,
        };
        // Showing a number is no question. BlueZ goes on at once.
        let at_once = matches!(question, Question::Over | Question::TypeThere(_));
        let as_number = method == "RequestPasskey";
        let answer: Answer = if at_once {
            call.return_value(None);
            Box::new(|_| ())
        } else {
            let wants_code = question == Question::Code;
            Box::new(move |said| match said {
                None => refuse(call),
                Some(_) if !wants_code => call.return_value(None),
                Some(code) if as_number => match code.trim().parse::<u32>() {
                    Ok(n) if n <= 999_999 => call.return_value(Some(&(n,).to_variant())),
                    _ => refuse(call),
                },
                Some(code) => call.return_value(Some(&(code.trim().chars().take(16).collect::<String>(),).to_variant())),
            })
        };
        let bus = self.bus.clone();
        glib::MainContext::default().spawn_local(async move {
            ask(name_of(&bus, &path).await, question, answer);
        });
    }
}

fn refuse(call: gio::DBusMethodInvocation) {
    call.return_dbus_error("org.bluez.Error.Rejected", "The user said no.");
}

async fn name_of(bus: &gio::DBusConnection, path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let args = (DEVICE, "Alias").to_variant();
    let r = bus.call_future(Some(BLUEZ), path, PROPERTIES, "Get", Some(&args), None, gio::DBusCallFlags::NONE, 2000).await;
    r.ok().and_then(|v| v.child_value(0).as_variant()?.get::<String>()).unwrap_or_default()
}

/// Reads what BlueZ has: a list of objects, each with interfaces, each with properties.
fn understand(all: &glib::Variant) -> State {
    let mut state = State::default();
    for object in all.iter() {
        let path = object.child_value(0).str().unwrap_or("").to_string();
        let parts: HashMap<String, glib::VariantDict> = object
            .child_value(1)
            .iter()
            .map(|i| (i.child_value(0).str().unwrap_or("").to_string(), glib::VariantDict::new(Some(&i.child_value(1)))))
            .collect();
        let yes = |d: &glib::VariantDict, k: &str| d.lookup::<bool>(k).ok().flatten().unwrap_or(false);
        let text = |d: &glib::VariantDict, k: &str| d.lookup::<String>(k).ok().flatten().unwrap_or_default();
        if let Some(a) = parts.get(ADAPTER) {
            // The first one, by name. A PC with two uses the built-in one.
            if state.radio.as_ref().is_none_or(|r| path < r.path) {
                state.radio = Some(Radio {
                    path,
                    name: text(a, "Alias"),
                    on: yes(a, "Powered"),
                    finding: yes(a, "Discovering"),
                    visible: yes(a, "Discoverable"),
                });
            }
        } else if let Some(d) = parts.get(DEVICE) {
            let address = text(d, "Address");
            let own = text(d, "Name");
            let alias = text(d, "Alias");
            state.devices.push(Device {
                path,
                // Without a name, BlueZ gives the address with dashes.
                named: !own.is_empty() || (!alias.is_empty() && alias.replace('-', ":") != address),
                name: if alias.is_empty() { address.clone() } else { alias },
                address,
                icon: text(d, "Icon"),
                paired: yes(d, "Paired"),
                connected: yes(d, "Connected"),
                battery: parts.get(BATTERY).and_then(|b| b.lookup::<u8>("Percentage").ok().flatten()),
                signal: d.lookup::<i16>("RSSI").ok().flatten(),
            });
        }
    }
    let first = state.radio.as_ref().map(|r| format!("{}/", r.path)).unwrap_or_default();
    state.devices.retain(|d| d.path.starts_with(&first));
    state.devices.sort_by_key(|d| (!d.connected, !d.paired, !d.named, -i32::from(d.signal.unwrap_or(-200)), d.name.to_lowercase()));
    state
}

impl State {
    /// A device by a part of its name, or its address.
    pub fn device(&self, name: &str) -> Done<&Device> {
        let n = name.trim().to_lowercase();
        if let Some(d) = self.devices.iter().find(|d| d.address.to_lowercase() == n || d.name.to_lowercase() == n) {
            return Ok(d);
        }
        let hits: Vec<&Device> = self.devices.iter().filter(|d| !n.is_empty() && d.name.to_lowercase().contains(&n)).collect();
        match hits.as_slice() {
            [one] => Ok(one),
            [] => Err(format!("There is no device \"{name}\". New ones have to be found first: iterumctl bluetooth find")),
            many => Err(format!("Several fit: {}", many.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Values<'a> = Vec<(&'a str, glib::Variant)>;

    fn object(path: &str, parts: Vec<(&str, Values)>) -> glib::Variant {
        let parts: HashMap<String, HashMap<String, glib::Variant>> =
            parts.into_iter().map(|(n, p)| (n.to_string(), p.into_iter().map(|(k, v)| (k.to_string(), v)).collect())).collect();
        glib::Variant::from_dict_entry(&path.to_variant(), &parts.to_variant())
    }

    fn device(n: u8, more: Values) -> glib::Variant {
        let address = format!("00:00:00:00:00:0{n}");
        let mut all: Values = vec![("Address", address.to_variant())];
        if !more.iter().any(|(k, _)| *k == "Alias") {
            all.push(("Alias", address.replace(':', "-").to_variant()));
        }
        all.extend(more);
        object(&format!("/org/bluez/hci0/dev_{n}"), vec![(DEVICE, all)])
    }

    fn state(all: Vec<glib::Variant>) -> State {
        understand(&glib::Variant::array_from_iter_with_type(glib::VariantTy::new("{sa{sa{sv}}}").unwrap(), all))
    }

    #[test]
    fn devices_are_read_and_put_in_order() {
        let s = state(vec![
            object("/org/bluez/hci1", vec![(ADAPTER, vec![("Alias", "second".to_variant())])]),
            object("/org/bluez/hci0", vec![(ADAPTER, vec![("Alias", "my pc".to_variant()), ("Powered", true.to_variant())])]),
            device(1, vec![("RSSI", (-90_i16).to_variant())]),
            device(2, vec![("Name", "Speaker".to_variant()), ("Alias", "Speaker".to_variant()), ("RSSI", (-80_i16).to_variant())]),
            device(3, vec![("Name", "Phone".to_variant()), ("Alias", "Phone".to_variant()), ("RSSI", (-40_i16).to_variant())]),
            device(4, vec![("Name", "Mouse".to_variant()), ("Alias", "Mouse".to_variant()), ("Paired", true.to_variant())]),
            device(
                5,
                vec![
                    ("Name", "WH-1000".to_variant()),
                    ("Alias", "Headphones".to_variant()),
                    ("Paired", true.to_variant()),
                    ("Connected", true.to_variant()),
                ],
            ),
            object("/org/bluez/hci1/dev_9", vec![(DEVICE, vec![("Address", "00:00:00:00:00:09".to_variant())])]),
        ]);
        let r = s.radio.as_ref().unwrap();
        assert_eq!((r.name.as_str(), r.on, r.finding), ("my pc", true, false));
        assert_eq!(
            s.devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["Headphones", "Mouse", "Phone", "Speaker", "00-00-00-00-00-01"]
        );
        assert!(!s.devices[4].named && s.devices[3].named);
        assert_eq!(state(vec![]), State::default());
    }

    #[test]
    fn a_battery_is_read() {
        let mut parts = vec![(DEVICE, vec![("Address", "00:00:00:00:00:01".to_variant())])];
        parts.push((BATTERY, vec![("Percentage", 80_u8.to_variant())]));
        let s = state(vec![object("/org/bluez/hci0", vec![(ADAPTER, vec![])]), object("/org/bluez/hci0/dev_1", parts)]);
        assert_eq!((s.devices[0].battery, s.devices[0].name.as_str()), (Some(80), "00:00:00:00:00:01"));
    }

    #[test]
    fn a_device_is_found_by_a_part_of_its_name() {
        let named = |n: u8, name: &str| device(n, vec![("Name", name.to_variant()), ("Alias", name.to_variant())]);
        let s = state(vec![
            object("/org/bluez/hci0", vec![(ADAPTER, vec![])]),
            named(1, "Red Speaker"),
            named(2, "Blue Speaker"),
            named(3, "Red"),
        ]);
        assert_eq!(s.device("blue").unwrap().name, "Blue Speaker");
        assert_eq!(s.device("red").unwrap().name, "Red", "the whole name counts most");
        assert_eq!(s.device("00:00:00:00:00:01").unwrap().name, "Red Speaker");
        assert!(s.device("speaker").unwrap_err().contains("Several fit"));
        assert!(s.device("green").is_err() && s.device("").is_err());
    }
}
