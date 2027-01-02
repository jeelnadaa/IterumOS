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
use iterum_kuroko::draw::Area;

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

/// A field by its name. A button with the same name isn't meant.
pub fn field<'a>(all: &'a [Thing], said: &str) -> Option<&'a Thing> {
    let fields = all.iter().filter(|t| t.is_field() && t.is_shown() && t.can_be_used());
    fields.filter_map(|t| Some((fit(&t.name, said)?, t))).max_by_key(|(how, _)| *how).map(|(_, t)| t)
}

/// Whether something lies in a thing, or is the thing itself.
pub fn is_in(all: &[Thing], inner: &Thing, outer: &Thing) -> bool {
    let mut i = all.iter().position(|t| t == inner);
    while let Some(n) = i {
        if (&all[n].bus, &all[n].path) == (&outer.bus, &outer.path) {
            return true;
        }
        i = all[n].parent.filter(|p| *p < n);
    }
    false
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

/// How far a place is from what the program says.
pub type Off = (f64, f64);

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

    /// Where it is as the program says, counted from the corner of what it draws. See [`Self::areas`].
    pub async fn said_area(&self, t: &Thing) -> Option<Area> {
        // 1: counted from the window.
        let v = self.call((&t.bus, &t.path), COMPONENT, "GetExtents", Some(&(1u32,).to_variant())).await?;
        let ((x, y, w, h),) = <((i32, i32, i32, i32),)>::from_variant(&v)?;
        (w > 0 && h > 0).then(|| Area(x.into(), y.into(), w.into(), h.into()))
    }

    /// Where some things really are, and how far that is from what the program says.
    ///
    /// GTK 4 forgets the inner spacing of everything a thing is in, which can be twenty points and more. What a box is wider
    /// than what fills it is that spacing, half of it on each side.
    pub async fn areas(&self, all: &[Thing], wanted: &[usize]) -> Vec<Option<(Area, Off)>> {
        // What they are in, and everything that is in the same.
        let mut up: Vec<usize> = vec![];
        for w in wanted {
            let mut at = all[*w].parent;
            while let Some(p) = at.filter(|p| !up.contains(p)) {
                up.push(p);
                at = all[p].parent;
            }
        }
        let mut ask: Vec<usize> =
            (0..all.len()).filter(|i| wanted.contains(i) || up.contains(i) || all[*i].parent.is_some_and(|p| up.contains(&p))).collect();
        ask.sort_unstable();
        let said: HashMap<usize, Area> = join_all(ask.iter().map(|i| self.said_area(&all[*i])))
            .await
            .into_iter()
            .zip(&ask)
            .filter_map(|(a, i)| Some((*i, a?)))
            .collect();
        let spaces: HashMap<usize, (f64, f64)> = up
            .iter()
            .filter_map(|p| {
                let inside: Vec<Area> = ask.iter().filter(|i| all[**i].parent == Some(*p)).filter_map(|i| said.get(i).copied()).collect();
                Some((*p, space(*said.get(p)?, &inside)))
            })
            .collect();
        wanted
            .iter()
            .map(|w| {
                let a = said.get(w)?;
                let (mut dx, mut dy) = (0.0, 0.0);
                let mut at = all[*w].parent;
                while let Some(p) = at {
                    let s = spaces.get(&p).copied().unwrap_or_default();
                    (dx, dy) = (dx + s.0, dy + s.1);
                    at = all[p].parent;
                }
                Some((Area(a.0 + dx, a.1 + dy, a.2, a.3), (dx, dy)))
            })
            .collect()
    }

    /// The same for a single one.
    pub async fn area(&self, all: &[Thing], t: &Thing) -> Option<(Area, Off)> {
        let i = all.iter().position(|x| x.path == t.path)?;
        self.areas(all, &[i]).await.into_iter().next()?
    }

    /// Presses something, as a screen reader does. Says whether it worked: GTK 4, for one, puts the keyboard into a field for
    /// nobody, and then a click has to do it.
    pub async fn press(&self, t: &Thing) -> bool {
        let at = (t.bus.as_str(), t.path.as_str());
        let done = if t.is_field() {
            self.call(at, COMPONENT, "GrabFocus", None).await
        } else {
            self.call(at, "org.a11y.atspi.Action", "DoAction", Some(&(0i32,).to_variant())).await
        };
        done.and_then(|v| <(bool,)>::from_variant(&v)) == Some((true,))
    }

    /// Everything that can be pressed, with its place. Asked all at once.
    pub async fn pressable(&self, all: &[Thing]) -> Vec<(Thing, Area)> {
        let used = |t: &Thing| t.is_shown() && t.can_be_used() && (t.is_pressed() || t.is_field());
        let wanted: Vec<usize> = (0..all.len()).filter(|i| used(&all[*i])).collect();
        let areas = self.areas(all, &wanted).await;
        let mut out: Vec<(Thing, Area)> = wanted.into_iter().zip(areas).filter_map(|(i, a)| Some((all[i].clone(), a?.0))).collect();
        // A row and the button that fills it would get two numbers on top of each other.
        out.dedup_by(|b, a| a.1 == b.1);
        out
    }

    /// What stands in a field. Nothing for a password, and for a program that doesn't say it.
    pub async fn content(&self, t: &Thing) -> Option<String> {
        if is_password(t) {
            return None;
        }
        let at = (t.bus.as_str(), t.path.as_str());
        let text = self.call(at, "org.a11y.atspi.Text", "GetText", Some(&(0i32, -1i32).to_variant())).await?;
        <(String,)>::from_variant(&text).map(|(t,)| t)
    }

    /// The same for all fields that are shown.
    pub async fn contents(&self, all: &[Thing]) -> HashMap<String, String> {
        /// More fields than any form has.
        const MOST: usize = 60;
        let mut out = HashMap::new();
        for t in all.iter().filter(|t| t.is_field() && t.is_shown()).take(MOST) {
            if let Some(text) = self.content(t).await {
                out.insert(t.path.clone(), text);
            }
        }
        out
    }

    /// Puts a text in the place of all that is in a field, without any keyboard.
    pub async fn replace(&self, t: &Thing, text: &str) -> bool {
        let at = (t.bus.as_str(), t.path.as_str());
        let done = self.call(at, "org.a11y.atspi.EditableText", "SetTextContents", Some(&(text,).to_variant())).await;
        done.and_then(|v| <(bool,)>::from_variant(&v)) == Some((true,))
    }

    /// Writes into a field without any keyboard, where the cursor is. For windows that don't have it.
    pub async fn write(&self, t: &Thing, text: &str) -> bool {
        let at = (t.bus.as_str(), t.path.as_str());
        let caret =
            self.call(at, "org.freedesktop.DBus.Properties", "Get", Some(&("org.a11y.atspi.Text", "CaretOffset").to_variant())).await;
        let caret = caret.and_then(|v| v.child_value(0).as_variant()).and_then(|v| v.get::<i32>()).unwrap_or(0).max(0);
        let args = (caret, text, text.chars().count() as i32).to_variant();
        let done = self.call(at, "org.a11y.atspi.EditableText", "InsertText", Some(&args)).await;
        done.and_then(|v| <(bool,)>::from_variant(&v)) == Some((true,))
    }

    /// The words of what lies at a place: the innermost thing that has a name and can be pressed, or a field.
    pub async fn at(&self, all: &[Thing], (x, y): (f64, f64)) -> String {
        let inside = |a: &Area| x >= a.0 && y >= a.1 && x < a.0 + a.2 && y < a.1 + a.3;
        let there = self.pressable(all).await;
        let size = |a: &Area| a.2 * a.3;
        there
            .iter()
            .filter(|(t, a)| inside(a) && !t.name.trim().is_empty())
            .min_by(|a, b| size(&a.1).total_cmp(&size(&b.1)))
            .map(|(t, _)| t.name.clone())
            .unwrap_or_default()
    }
}

/// Where a thing begins in one direction, and how long it is there.
type Part<'a> = &'a dyn Fn(&Area) -> (f64, f64);

/// The inner spacing of a box that GTK doesn't tell, from what is in it.
fn space(a: Area, inside: &[Area]) -> (f64, f64) {
    /// What is left at the end, if everything begins at the very edge. More than this is room that nobody uses.
    const MOST: f64 = 48.0;
    if inside.is_empty() {
        return (0.0, 0.0);
    }
    let rest = |from: f64, long: f64, part: Part| {
        let first = inside.iter().map(|i| part(i).0).fold(f64::MAX, f64::min);
        let last = inside.iter().map(|i| part(i).0 + part(i).1).fold(f64::MIN, f64::max);
        let rest = from + long - last;
        if (first - from).abs() < 0.5 && (2.0..=MOST).contains(&rest) { rest } else { 0.0 }
    };
    // In the direction in which things follow each other there may just be room after the last one.
    let in_row = |part: Part| inside.len() > 1 && inside.windows(2).all(|w| part(&w[0]).0 + part(&w[0]).1 <= part(&w[1]).0 + 0.5);
    let (across, down): (Part, Part) = (&|i| (i.0, i.2), &|i| (i.1, i.3));
    let (x, y) = (rest(a.0, a.2, across), rest(a.1, a.3, down));
    let same = (x - y).abs() < 0.5;
    let half = |v: f64, trusted: bool| if trusted { (v / 2.0).floor() } else { 0.0 };
    (half(x, same || !in_row(across)), half(y, same || !in_row(down)))
}

/// Only what is in one window, if the program has several. They are told apart by their titles.
pub fn only_window(all: &[Thing], title: &str) -> Option<Vec<Thing>> {
    let windows: Vec<usize> = (1..all.len()).filter(|i| all[*i].parent == Some(0)).collect();
    if windows.len() < 2 {
        return None;
    }
    let mine = *windows.iter().find(|i| all[**i].name == title)?;
    let mut at: HashMap<usize, usize> = [(0, 0), (mine, 1)].into();
    let mut out = vec![all[0].clone(), all[mine].clone()];
    // Whatever something is in comes before it in the list.
    for (i, t) in all.iter().enumerate().skip(mine + 1) {
        if let Some(p) = t.parent.and_then(|p| at.get(&p)).copied().filter(|p| *p > 0) {
            at.insert(i, out.len());
            out.push(Thing { parent: Some(p), ..t.clone() });
        }
    }
    Some(out)
}

/// The best thing with this name, also one that can't be pressed. For pointing at it.
pub fn best_of_all<'a>(all: &'a [Thing], said: &str) -> Option<&'a Thing> {
    best(all, said).or_else(|| {
        let fits = all.iter().enumerate().skip(1).filter(|(_, t)| t.is_shown()).filter_map(|(i, t)| Some((fit(&t.name, said)?, i, t)));
        fits.max_by_key(|(how, i, _)| (*how, *i)).map(|(_, _, t)| t)
    })
}

/// What is there, in words and in the order it stands there. What a password field holds is never read.
pub fn tell(all: &[Thing], contents: &HashMap<String, String>) -> String {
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
        let inside = match contents.get(&t.path).map(|c| c.trim()) {
            None => String::new(),
            Some("") => ", empty".into(),
            Some(c) if c.chars().count() > 300 => format!(", in it: {}…", c.chars().take(300).collect::<String>()),
            Some(c) => format!(", in it: {c}"),
        };
        let line = format!("{kind}: {name}{inside}{more}");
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
    fn windows_of_one_program_are_told_apart() {
        let mut all = vec![
            thing("Program", 75, 0),
            thing("One", 23, 0),
            thing("Two", 23, 0),
            thing("Save", 43, 1),
            thing("Save", 43, 2),
            thing("x", 39, 4),
        ];
        all[0].parent = None;
        let two = only_window(&all, "Two").unwrap();
        assert_eq!(
            two.iter().map(|t| (t.name.as_str(), t.parent)).collect::<Vec<_>>(),
            [("Program", None), ("Two", Some(0)), ("Save", Some(1)), ("x", Some(2))]
        );
        assert!(only_window(&all, "Three").is_none() && only_window(&all[..2], "One").is_none());
    }

    #[test]
    fn spacing_that_gtk_forgets_is_found() {
        // The column of a page in Settings, one of its rows, and the switch in it, as GTK tells them.
        assert_eq!(
            space(Area(200.0, 54.0, 700.0, 1226.0), &[Area(200.0, 54.0, 668.0, 64.0), Area(200.0, 130.0, 668.0, 220.0)]),
            (16.0, 0.0)
        );
        assert_eq!(space(Area(216.0, 421.0, 636.0, 61.0), &[Area(216.0, 421.0, 636.0, 36.0)]), (0.0, 12.0));
        assert_eq!(space(Area(677.0, 421.0, 175.0, 36.0), &[Area(677.0, 421.0, 59.0, 30.0), Area(794.0, 421.0, 52.0, 30.0)]), (3.0, 3.0));
        // A column with a little room after its last part.
        assert_eq!(space(Area(0.0, 0.0, 700.0, 100.0), &[Area(0.0, 0.0, 668.0, 30.0), Area(0.0, 40.0, 668.0, 40.0)]), (16.0, 0.0));
        // One that is told rightly, and one with much room.
        assert_eq!(space(Area(0.0, 0.0, 900.0, 540.0), &[Area(0.0, 0.0, 200.0, 540.0), Area(200.0, 0.0, 700.0, 540.0)]), (0.0, 0.0));
        assert_eq!(space(Area(0.0, 0.0, 900.0, 540.0), &[Area(0.0, 0.0, 300.0, 40.0)]), (0.0, 0.0));
        assert_eq!(space(Area(0.0, 0.0, 9.0, 9.0), &[]), (0.0, 0.0));
    }

    #[test]
    fn a_field_is_found_by_its_name_and_told_with_its_text() {
        // The label of a button with the same name is no field, and one inside the other is the same place.
        let all = vec![thing("Form", 23, 0), thing("Name", 79, 0), thing("Name", 43, 0), thing("inner", 61, 1), thing("Code", 40, 0)];
        assert_eq!(field(&all, "name"), Some(&all[1]));
        assert_eq!(field(&all, "address"), None);
        assert!(is_in(&all, &all[3], &all[1]) && is_in(&all, &all[1], &all[1]) && !is_in(&all, &all[1], &all[3]));
        let said = tell(&all, &HashMap::from([("/Name".to_string(), "Ada\n".to_string()), ("/inner".to_string(), String::new())]));
        assert!(
            said.contains("field: Name, in it: Ada") && said.contains("field: inner, empty") && said.contains("password field: Code"),
            "{said}"
        );
    }

    #[test]
    fn what_is_around_it_is_known_to_the_rules() {
        let all = vec![thing("Mail", 23, 0), thing("Box", 39, 0), thing("Send", 43, 1), thing("Message", 61, 1), thing("Other", 43, 0)];
        assert_eq!(around(&all, &all[3]), "Send");
    }
}
