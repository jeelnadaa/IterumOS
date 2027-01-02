// SPDX-License-Identifier: GPL-3.0-or-later
//! What is on the screen, as screen readers hear it (AT-SPI): every button, field and row with its name, and what it does.
//!
//! Programs say this themselves, so no picture is needed, and it takes milliseconds. What was read once is kept until the
//! program says that something changed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use futures_util::future::join_all;
use glib::variant::{FromVariant, ToVariant};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
/// A page of a browser can have tens of thousands. What is further in than this is asked for when it is needed.
const MOST: usize = 4000;
const WAIT_MS: i32 = 1500;

/// States, as bits. The numbers are those of AT-SPI.
const CHECKED: u64 = 1 << 4;
const FOCUSED: u64 = 1 << 12;
const SENSITIVE: u64 = 1 << 24;
const SHOWING: u64 = 1 << 25;
/// Roles, by the numbers of AT-SPI.
const PASSWORD: u32 = 40;
const FIELDS: [u32; 5] = [61, 79, 40, 52, 11];
/// What people press: buttons, switches, ticks, menu entries, links, tabs, rows.
const PRESSED: [u32; 14] = [43, 62, 7, 44, 35, 8, 45, 88, 37, 32, 91, 66, 129, 130];

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub bus: String,
    pub path: String,
    pub name: String,
    pub role: u32,
    pub states: u64,
    /// The place of what it is in, in the list. The first one is the window.
    pub parent: Option<usize>,
}

impl Thing {
    pub fn is_shown(&self) -> bool {
        self.states & SHOWING != 0
    }

    pub fn can_be_used(&self) -> bool {
        self.states & SENSITIVE != 0
    }

    pub fn is_field(&self) -> bool {
        FIELDS.contains(&self.role)
    }

    fn is_pressed(&self) -> bool {
        PRESSED.contains(&self.role)
    }
}

/// How well a name fits what somebody said. Nothing when it is something else.
pub fn fit(name: &str, said: &str) -> Option<u32> {
    let plain = |t: &str| {
        t.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ')
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (name, said) = (plain(name), plain(said));
    if name.is_empty() || said.is_empty() {
        return None;
    }
    let inside = format!(" {name} ").contains(&format!(" {said} "));
    Some(match () {
        () if name == said => 100,
        () if name.starts_with(&format!("{said} ")) => 80,
        () if inside => 60,
        // "Save" for "Save as…" is fine, and "ave" for "Save" isn't.
        () if said.len() >= 4 && name.split(' ').any(|w| w.starts_with(&said)) => 40,
        () => return None,
    })
}

/// The best thing to press with this name. Of two that fit equally, the one that is further in front: dialogs come last.
pub fn best<'a>(all: &'a [Thing], said: &str) -> Option<&'a Thing> {
    all.iter()
        .enumerate()
        .filter(|(_, t)| t.is_shown() && t.can_be_used() && (t.is_pressed() || t.is_field()))
        .filter_map(|(i, t)| Some((fit(&t.name, said)? * 10 + u32::from(t.is_pressed()), i, t)))
        .max_by_key(|(how, i, _)| (*how, *i))
        .map(|(_, _, t)| t)
}

/// Words around a thing, for the rules: what the window and the boxes it is in are called, and the buttons beside it.
pub fn around(all: &[Thing], at: &Thing) -> String {
    let i = all.iter().position(|t| t == at);
    let mut words = vec![];
    let parent = i.and_then(|i| all[i].parent);
    for t in all.iter().filter(|t| t.parent == parent && t.is_shown() && t.is_pressed()).take(12) {
        words.push(t.name.as_str());
    }
    words.retain(|w| !w.is_empty() && *w != at.name);
    words.join(" ")
}

#[derive(Clone)]
pub struct Eyes {
    bus: gio::DBusConnection,
    /// What each program showed last.
    kept: Rc<RefCell<HashMap<String, Rc<Vec<Thing>>>>>,
}

type Reference = (String, glib::variant::ObjectPath);

impl Eyes {
    /// The bus that programs and screen readers talk over. It is started by asking for it.
    pub async fn open() -> Result<Self, String> {
        let bad = |e: glib::Error| format!("Programs can't be asked what they show: {e}");
        let session = gio::bus_get_future(gio::BusType::Session).await.map_err(bad)?;
        let a = session
            .call_future(Some("org.a11y.Bus"), "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None, None, gio::DBusCallFlags::NONE, 3000)
            .await
            .map_err(bad)?;
        let (address,) = <(String,)>::from_variant(&a).ok_or("The bus for screen readers has no address.")?;
        let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
        let bus = gio::DBusConnection::for_address_future(&address, flags, None).await.map_err(bad)?;
        let me = Self { bus, kept: Rc::default() };
        me.follow();
        Ok(me)
    }

    /// Forgets what a program showed as soon as it says that something changed.
    fn follow(&self) {
        let kept = self.kept.clone();
        let heard = self.bus.subscribe_to_signal(
            None,
            Some("org.a11y.atspi.Event.Object"),
            None,
            None,
            None,
            gio::DBusSignalFlags::NONE,
            move |s| {
                kept.borrow_mut().remove(s.sender_name);
            },
        );
        std::mem::forget(heard);
    }

    /// Programs tell about changes only while a task is done. At other times nobody would listen, and all that talking
    /// would cost time for nothing.
    pub fn watch(&self, on: bool) {
        self.kept.borrow_mut().clear();
        for event in ["object:children-changed", "object:state-changed", "object:property-change", "object:text-changed"] {
            self.bus.call(
                Some("org.a11y.atspi.Registry"),
                "/org/a11y/atspi/registry",
                "org.a11y.atspi.Registry",
                if on { "RegisterEvent" } else { "DeregisterEvent" },
                Some(&(event,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                WAIT_MS,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }

    async fn call(&self, t: (&str, &str), face: &str, method: &str, args: Option<&glib::Variant>) -> Option<glib::Variant> {
        self.bus.call_future(Some(t.0), t.1, face, method, args, None, gio::DBusCallFlags::NONE, WAIT_MS).await.ok()
    }

    /// The names on the bus of every program, and the process behind each.
    async fn programs(&self) -> Vec<(String, u32)> {
        let Some(v) = self.call(("org.a11y.atspi.Registry", ROOT), ACCESSIBLE, "GetChildren", None).await else { return vec![] };
        let Some((all,)) = <(Vec<Reference>,)>::from_variant(&v) else { return vec![] };
        let pid = |bus: String| async move {
            let args = (bus.as_str(),).to_variant();
            let v = self
                .call(("org.freedesktop.DBus", "/org/freedesktop/DBus"), "org.freedesktop.DBus", "GetConnectionUnixProcessID", Some(&args))
                .await?;
            Some((bus, <(u32,)>::from_variant(&v)?.0))
        };
        join_all(all.into_iter().map(|(bus, _)| pid(bus))).await.into_iter().flatten().collect()
    }

    async fn thing(&self, (bus, path): &(String, String), parent: Option<usize>) -> Option<(Thing, Vec<(String, String)>)> {
        let t = (bus.as_str(), path.as_str());
        let name = (ACCESSIBLE, "Name").to_variant();
        // All at once: a step may not wait for a row of questions.
        let (name, role, states, children) = futures_util::join!(
            self.call(t, "org.freedesktop.DBus.Properties", "Get", Some(&name)),
            self.call(t, ACCESSIBLE, "GetRole", None),
            self.call(t, ACCESSIBLE, "GetState", None),
            self.call(t, ACCESSIBLE, "GetChildren", None)
        );
        let (role,) = <(u32,)>::from_variant(&role?)?;
        let (states,) = <(Vec<u32>,)>::from_variant(&states?)?;
        let states = u64::from(states.first().copied().unwrap_or(0)) | u64::from(states.get(1).copied().unwrap_or(0)) << 32;
        let name = name.and_then(|n| n.child_value(0).as_variant()).and_then(|n| n.str().map(String::from)).unwrap_or_default();
        let children = children.and_then(|c| <(Vec<Reference>,)>::from_variant(&c)).map(|c| c.0).unwrap_or_default();
        let thing = Thing { bus: bus.clone(), path: path.clone(), name, role, states, parent };
        Some((thing, children.into_iter().map(|(b, p)| (b, p.as_str().to_string())).collect()))
    }

    /// Everything one program shows. Windows that aren't on the screen are left out with all that is in them.
    async fn read(&self, bus: &str) -> Vec<Thing> {
        let mut out = vec![];
        let mut next: Vec<((String, String), Option<usize>)> = vec![((bus.to_string(), ROOT.to_string()), None)];
        while !next.is_empty() && out.len() < MOST {
            let level = std::mem::take(&mut next);
            let found = join_all(level.iter().take(MOST).map(|(r, parent)| self.thing(r, *parent))).await;
            for (thing, children) in found.into_iter().flatten() {
                // The program itself is never "showing".
                if thing.parent.is_some() && !thing.is_shown() {
                    continue;
                }
                let i = out.len();
                out.push(thing);
                next.extend(children.into_iter().filter(|(_, p)| !p.ends_with("/null")).map(|c| (c, Some(i))));
            }
        }
        out
    }

    /// What the program with this process shows, from memory if nothing changed.
    pub async fn of_process(&self, pid: u32) -> Option<Rc<Vec<Thing>>> {
        let (bus, _) = self.programs().await.into_iter().find(|(_, p)| *p == pid)?;
        if let Some(k) = self.kept.borrow().get(&bus) {
            return Some(k.clone());
        }
        // Put there first: what changes while it is read takes it away again.
        let empty = Rc::new(vec![]);
        self.kept.borrow_mut().insert(bus.clone(), empty);
        let all = Rc::new(self.read(&bus).await);
        if let Some(k) = self.kept.borrow_mut().get_mut(&bus) {
            *k = all.clone();
        }
        Some(all)
    }

    /// Presses something, as a screen reader does. Gives the place for a click where the program can't be asked, counted
    /// from the corner of its window: GTK 4 puts the keyboard into a field for nobody.
    pub async fn press(&self, t: &Thing) -> Result<Option<(f64, f64)>, String> {
        let at = (t.bus.as_str(), t.path.as_str());
        let done = if t.is_field() {
            self.call(at, COMPONENT, "GrabFocus", None).await
        } else {
            self.call(at, "org.a11y.atspi.Action", "DoAction", Some(&(0i32,).to_variant())).await
        };
        if done.and_then(|v| <(bool,)>::from_variant(&v)) == Some((true,)) {
            return Ok(None);
        }
        // 1: counted from the window.
        let place = self.call(at, COMPONENT, "GetExtents", Some(&(1u32,).to_variant())).await;
        match place.and_then(|v| <((i32, i32, i32, i32),)>::from_variant(&v)) {
            Some(((x, y, w, h),)) if w > 0 && h > 0 => Ok(Some((f64::from(x) + f64::from(w) / 2.0, f64::from(y) + f64::from(h) / 2.0))),
            _ => Err(format!("\"{}\" can't be pressed.", t.name)),
        }
    }
}

/// What is there, in words and in the order it stands there. What a password field holds is never read.
pub fn tell(all: &[Thing]) -> String {
    /// A model pays for every word, and the rest can be asked for after scrolling.
    const LINES: usize = 300;
    let mut out: Vec<String> = vec![];
    for t in all.iter().skip(1).filter(|t| t.is_shown() && !t.name.trim().is_empty()) {
        let kind = match t.role {
            PASSWORD => "password field",
            r if FIELDS.contains(&r) => "field",
            7 | 44 | 130 => "switch",
            88 => "link",
            37 => "tab",
            32 | 91 => "row",
            8 | 35 | 45 => "menu entry",
            43 | 62 | 66 | 129 => "button",
            23 | 16 => "window",
            _ => "text",
        };
        let mut name: String = t.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.chars().count() > 300 {
            name = name.chars().take(300).chain(['…']).collect();
        }
        let more = match (t.states & CHECKED != 0, t.can_be_used() || kind == "text", t.states & FOCUSED != 0) {
            (true, ..) => " (on)",
            (_, false, _) => " (can't be used now)",
            (.., true) => " (has the keyboard)",
            _ => "",
        };
        let line = format!("{kind}: {name}{more}");
        // A button has a label inside with the same words.
        if out.last().is_none_or(|l| !(kind == "text" && l.contains(&name))) {
            out.push(line);
        }
        if out.len() == LINES {
            out.push("… and more".into());
            break;
        }
    }
    out.join("\n")
}

/// The field or button that has the keyboard.
pub fn focused(all: &[Thing]) -> Option<&Thing> {
    all.iter().rfind(|t| t.states & FOCUSED != 0 && t.is_shown())
}

pub fn is_password(t: &Thing) -> bool {
    t.role == PASSWORD
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(name: &str, role: u32, parent: usize) -> Thing {
        Thing { bus: ":1.1".into(), path: format!("/{name}"), name: name.into(), role, states: SHOWING | SENSITIVE, parent: Some(parent) }
    }

    #[test]
    fn the_right_thing_is_found_by_what_people_say() {
        let mut all = vec![
            thing("Files", 23, 0),
            thing("Save as…", 43, 0),
            thing("Save", 43, 0),
            thing("Don't save", 43, 0),
            thing("Saved searches", 32, 0),
            thing("Name", 79, 0),
        ];
        let b = |all: &[Thing], t: &str| best(all, t).map(|t| t.name.clone());
        assert_eq!(b(&all, "save").as_deref(), Some("Save"));
        assert_eq!(b(&all, "save as").as_deref(), Some("Save as…"));
        assert_eq!(b(&all, "don't save").as_deref(), Some("Don't save"));
        assert_eq!(b(&all, "name").as_deref(), Some("Name"));
        assert_eq!(b(&all, "files"), None, "a window isn't pressed");
        assert_eq!(b(&all, "delete"), None);
        all[2].states = SHOWING;
        assert_ne!(b(&all, "save").as_deref(), Some("Save"), "one that is switched off can't be pressed");
        assert_eq!((fit("Save", "ave"), fit("", "x"), fit("x", "")), (None, None, None));
    }

    #[test]
    fn what_is_around_it_is_known_to_the_rules() {
        let all = vec![thing("Mail", 23, 0), thing("Box", 39, 0), thing("Send", 43, 1), thing("Message", 61, 1), thing("Other", 43, 0)];
        assert_eq!(around(&all, &all[3]), "Send");
    }
}
