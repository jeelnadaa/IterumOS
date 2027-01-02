// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends files to a phone or another PC, and takes what they send. Both through `obexd`, the part of BlueZ for it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gio::glib::{self, Variant, variant::ToVariant};

use crate::Done;

const OBEX: &str = "org.bluez.obex";
const TOP: &str = "/org/bluez/obex";
const TRANSFER: &str = "org.bluez.obex.Transfer1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OURS: &str = "/org/iterum/files";
const AGENT: &str = r#"<node><interface name="org.bluez.obex.Agent1"><method name="Release"/><method name="Cancel"/>
<method name="AuthorizePush"><arg type="o"/><arg type="s" direction="out"/></method></interface></node>"#;
/// Somebody has to take the phone and say yes.
const PATIENCE: i32 = 90_000;

fn words(e: &glib::Error) -> String {
    let name = gio::DBusError::remote_error(e).unwrap_or_default();
    let text = e.message().to_lowercase();
    if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") {
        "The part of Bluetooth that sends files isn't installed.".into()
    } else if text.contains("forbidden") || text.contains("rejected") || text.contains("not acceptable") {
        "The other device said no.".into()
    } else if text.contains("host is down") || text.contains("timed out") || text.contains("timeout") || text.contains("unable to find") {
        "The device can't be reached. Is it on and near, and does it take files?".into()
    } else {
        "The file couldn't be sent.".into()
    }
}

/// How far a file is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Way {
    pub sent: u64,
    pub size: u64,
}

async fn call(bus: &gio::DBusConnection, path: &str, interface: &str, method: &str, args: Option<Variant>) -> Done<Variant> {
    bus.call_future(Some(OBEX), path, interface, method, args.as_ref(), None, gio::DBusCallFlags::NONE, PATIENCE)
        .await
        .map_err(|e| words(&e))
}

fn props(v: &Variant) -> HashMap<String, Variant> {
    v.get().unwrap_or_default()
}

fn state(v: &HashMap<String, Variant>) -> Option<String> {
    v.get("Status").and_then(|s| s.str().map(Into::into))
}

/// Waits until a file is through. `say` hears how far it is, and ends it by saying no.
async fn follow(bus: &gio::DBusConnection, transfer: &str, first: HashMap<String, Variant>, say: &dyn Fn(Way) -> bool) -> Done {
    let way = Rc::new(Cell::new(Way::default()));
    let end: Rc<RefCell<Option<String>>> = Rc::default();
    let take = {
        let (way, end) = (way.clone(), end.clone());
        move |p: &HashMap<String, Variant>| {
            let mut w = way.get();
            let number = |k: &str| p.get(k).and_then(Variant::get::<u64>);
            w.size = number("Size").unwrap_or(w.size);
            w.sent = number("Transferred").unwrap_or(w.sent);
            way.set(w);
            if let Some(s) = state(p).filter(|s| s == "complete" || s == "error") {
                end.replace(Some(s));
            }
        }
    };
    take(&first);
    let t = take.clone();
    let heard = bus.subscribe_to_signal(
        Some(OBEX),
        Some(PROPERTIES),
        Some("PropertiesChanged"),
        Some(transfer),
        None,
        gio::DBusSignalFlags::NONE,
        move |s| t(&props(&s.parameters.child_value(1))),
    );
    let all = (TRANSFER,).to_variant();
    let mut gone = 0;
    loop {
        // What changed before we listened. It is gone soon after its end, which then was told by the signal.
        match call(bus, transfer, PROPERTIES, "GetAll", Some(all.clone())).await {
            Ok(v) => take(&props(&v.child_value(0))),
            Err(_) => gone += 1,
        }
        if let Some(e) = end.borrow().as_deref() {
            drop(heard);
            return if e == "complete" { Ok(()) } else { Err("The other device said no, or it went away.".into()) };
        }
        if gone > 3 {
            return Err("The other device said no, or it went away.".into());
        }
        if !say(way.get()) {
            let _ = call(bus, transfer, TRANSFER, "Cancel", None).await;
            return Err("Stopped.".into());
        }
        glib::timeout_future(Duration::from_millis(200)).await;
    }
}

/// Sends files to the device with this address, one after the other. `say` hears which one and how far it is.
pub async fn send(address: &str, files: &[PathBuf], say: impl Fn(usize, Way) -> bool) -> Done {
    for f in files {
        // Said before anybody has to take their phone.
        if !f.is_file() {
            return Err("Only files can be sent, not folders. Pack a folder first.".into());
        }
    }
    let bus = gio::bus_get_future(gio::BusType::Session).await.map_err(|e| words(&e))?;
    let how: HashMap<&str, Variant> = [("Target", "opp".to_variant())].into();
    let session = call(&bus, TOP, "org.bluez.obex.Client1", "CreateSession", Some((address, how).to_variant())).await?;
    let session = session.child_value(0).str().unwrap_or("").to_string();
    let mut result = Ok(());
    for (i, f) in files.iter().enumerate() {
        let name = f.to_string_lossy().into_owned();
        result = match call(&bus, &session, "org.bluez.obex.ObjectPush1", "SendFile", Some((name,).to_variant())).await {
            Ok(r) => {
                let t = r.child_value(0).str().unwrap_or("").to_string();
                follow(&bus, &t, props(&r.child_value(1)), &|w| say(i, w)).await
            }
            Err(e) => Err(e),
        };
        if result.is_err() {
            break;
        }
    }
    if let Ok(s) = glib::variant::ObjectPath::try_from(session) {
        let _ = call(&bus, TOP, "org.bluez.obex.Client1", "RemoveSession", Some((s,).to_variant())).await;
    }
    result
}

/// Something that a device wants to send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    /// The address of the device.
    pub from: String,
    pub name: String,
    pub size: u64,
}

/// Says yes or no to an offer.
pub type Yes = Box<dyn FnOnce(bool)>;

/// What the last part of a path may be. Others choose this name, so it must not lead out of the folder or hide itself.
fn safe(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let t: String = last.chars().filter(|c| !c.is_control() && *c != '\u{202e}').take(120).collect();
    let t = t.trim().trim_start_matches('.').to_string();
    if t.is_empty() { "file".into() } else { t }
}

/// A place that isn't taken yet: "photo.jpg", "photo 2.jpg".
fn free(folder: &Path, name: &str) -> PathBuf {
    let (stem, end) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() < 9 => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..).map(|n| folder.join(if n == 1 { name.to_string() } else { format!("{stem} {n}{end}") })).find(|p| !p.exists()).unwrap_or_default()
}

/// Takes files from now on, into `folder`. `ask` is asked for each, and `done` hears what became of it.
pub async fn receive(
    folder: PathBuf,
    ask: impl Fn(Offer, Yes) + 'static,
    done: impl Fn(Offer, Done<PathBuf>) + 'static,
) -> Done<Receiving> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.map_err(|e| words(&e))?;
    let info = gio::DBusNodeInfo::for_xml(AGENT).ok().and_then(|n| n.lookup_interface("org.bluez.obex.Agent1")).ok_or("no agent")?;
    let (ask, done, b) = (Rc::new(ask), Rc::new(done), bus.clone());
    let id = bus
        .register_object(OURS, &info)
        .method_call(move |_, _, _, _, method, args, answer| {
            if method != "AuthorizePush" {
                return answer.return_value(None);
            }
            let (ask, done, bus, folder) = (ask.clone(), done.clone(), b.clone(), folder.clone());
            let transfer = args.child_value(0).str().unwrap_or("").to_string();
            glib::MainContext::default().spawn_local(async move {
                let all = call(&bus, &transfer, PROPERTIES, "GetAll", Some((TRANSFER,).to_variant())).await;
                let p = all.map(|v| props(&v.child_value(0))).unwrap_or_default();
                let text = |p: &HashMap<String, Variant>, k: &str| p.get(k).and_then(|v| v.str().map(String::from)).unwrap_or_default();
                let from = match text(&p, "Session") {
                    s if s.is_empty() => String::new(),
                    s => {
                        let q = ("org.bluez.obex.Session1", "Destination").to_variant();
                        let r = call(&bus, &s, PROPERTIES, "Get", Some(q)).await;
                        r.ok().and_then(|v| v.child_value(0).as_variant()?.get::<String>()).unwrap_or_default()
                    }
                };
                let offer = Offer { from, name: safe(&text(&p, "Name")), size: p.get("Size").and_then(Variant::get).unwrap_or(0) };
                let (o, place) = (offer.clone(), free(&folder, &offer.name));
                let yes: Yes = Box::new(move |yes| {
                    if !yes {
                        return answer.return_dbus_error("org.bluez.obex.Error.Rejected", "The user said no.");
                    }
                    answer.return_value(Some(&(place.to_string_lossy().into_owned(),).to_variant()));
                    glib::MainContext::default().spawn_local(async move {
                        let r = follow(&bus, &transfer, HashMap::new(), &|_| true).await;
                        // Half a file is worse than none.
                        if r.is_err() {
                            let _ = std::fs::remove_file(&place);
                        }
                        done(o, r.map(|()| place));
                    });
                });
                ask(offer, yes);
            });
        })
        .build()
        .map_err(|e| e.message().to_string())?;
    let me = Receiving { bus: bus.clone(), id: Some(id) };
    let path = glib::variant::ObjectPath::try_from(OURS).map_err(|e| e.to_string())?;
    call(&bus, TOP, "org.bluez.obex.AgentManager1", "RegisterAgent", Some((path,).to_variant())).await?;
    Ok(me)
}

/// Files are taken as long as this is kept.
pub struct Receiving {
    bus: gio::DBusConnection,
    id: Option<gio::RegistrationId>,
}

impl Drop for Receiving {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            let _ = self.bus.unregister_object(id);
        }
        if let Ok(path) = glib::variant::ObjectPath::try_from(OURS) {
            let a = (path,).to_variant();
            // Nobody waits for the answer: it may be that the service is gone already.
            self.bus.call(
                Some(OBEX),
                TOP,
                "org.bluez.obex.AgentManager1",
                "UnregisterAgent",
                Some(&a),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                2000,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_others_stay_in_the_folder() {
        for (given, want) in [
            ("photo.jpg", "photo.jpg"),
            ("../../.bashrc", "bashrc"),
            ("C:\\Users\\a\\b.txt", "b.txt"),
            (".hidden", "hidden"),
            ("..", "file"),
            ("", "file"),
            ("a\nb\u{202e}gpj.exe", "abgpj.exe"),
        ] {
            assert_eq!(safe(given), want, "{given:?}");
        }
        assert!(safe(&"x".repeat(4000)).len() <= 120);
    }

    #[test]
    fn nothing_is_replaced() {
        let d = std::env::temp_dir().join(format!("iterum-receive-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free(&d, "a.txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), "").unwrap();
        std::fs::write(d.join("a 2.txt"), "").unwrap();
        assert_eq!(free(&d, "a.txt"), d.join("a 3.txt"));
        assert_eq!(free(&d, "no end"), d.join("no end"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
