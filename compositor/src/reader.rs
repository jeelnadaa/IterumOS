// SPDX-License-Identifier: GPL-3.0-or-later
//! Lets a screen reader hear keys (SPEC section 13). On Wayland no program hears what is typed elsewhere, so
//! screen readers ask the compositor for the keys they need, over D-Bus: `org.freedesktop.a11y.KeyboardMonitor`.
//!
//! The name on the bus is only there while the screen reader is switched on in Settings. Otherwise any program
//! could listen to what is typed.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gio::prelude::*;
use tracing::warn;

const NAME: &str = "org.freedesktop.a11y.Manager";
const PATH: &str = "/org/freedesktop/a11y/Manager";
const INTERFACE: &str = "org.freedesktop.a11y.KeyboardMonitor";
const ABOUT: &str = r#"<node><interface name="org.freedesktop.a11y.KeyboardMonitor">
<method name="GrabKeyboard"/><method name="UngrabKeyboard"/><method name="WatchKeyboard"/><method name="UnwatchKeyboard"/>
<method name="SetKeyGrabs"><arg type="au" name="modifiers" direction="in"/><arg type="a(uu)" name="keystrokes" direction="in"/></method>
<signal name="KeyEvent"><arg type="b" name="released"/><arg type="u" name="state"/><arg type="u" name="keysym"/><arg type="u" name="unichar"/><arg type="q" name="keycode"/></signal>
</interface></node>"#;
/// A second tap on a key of the screen reader within this time is meant for the program.
const TWICE: Duration = Duration::from_millis(500);
/// Caps Lock and Num Lock don't make another shortcut of one.
const LOCKS: u32 = 2 | 16;

/// What one screen reader asked for.
#[derive(Clone, Debug, Default, PartialEq)]
struct Wish {
    client: String,
    watch: bool,
    all: bool,
    /// Keys such as Insert that turn the ones after them into commands.
    modifiers: Vec<u32>,
    /// A key with the modifiers held.
    strokes: Vec<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub released: bool,
    /// Held modifiers as X counts them.
    pub state: u32,
    pub sym: u32,
    pub letter: u32,
    pub code: u32,
}

/// Which keys go to the screen reader, and which go on to programs.
#[derive(Debug, Default)]
struct Sorter {
    held: Vec<u32>,
    taken: Vec<u32>,
    last: Option<(u32, Instant)>,
}

impl Sorter {
    /// Whether the screen reader hears of a key, and whether nobody else does.
    fn key(&mut self, w: &Wish, k: Key, now: Instant) -> (bool, bool) {
        if k.released {
            self.held.retain(|c| *c != k.code);
            let taken = self.taken.contains(&k.code);
            self.taken.retain(|c| *c != k.code);
            return (taken || w.watch, taken);
        }
        let ours = w.modifiers.contains(&k.sym);
        // It repeats while it is held. That isn't a second tap.
        let again = self.held.contains(&k.code);
        if ours && !again {
            let twice = self.last.take().is_some_and(|(c, at)| c == k.code && now.duration_since(at) < TWICE);
            if twice {
                return (w.watch, false);
            }
            self.last = Some((k.code, now));
            self.held.push(k.code);
        } else if !ours {
            self.last = None;
        }
        let stroke = w.strokes.iter().any(|(sym, state)| *sym == k.sym && *state & !LOCKS == k.state & !LOCKS);
        let take = w.all || ours || !self.held.is_empty() || stroke;
        if take && !self.taken.contains(&k.code) {
            self.taken.push(k.code);
        }
        (take || w.watch, take)
    }
}

type Shared = Arc<Mutex<(Vec<Wish>, Option<gio::DBusConnection>)>>;

/// The connection to screen readers. Without one it costs nothing.
#[derive(Default)]
pub struct Reader {
    shared: Option<(Shared, glib::MainLoop)>,
    sorters: Vec<(String, Sorter)>,
}

impl Reader {
    pub fn switch(&mut self, on: bool) {
        match (&self.shared, on) {
            (None, true) => {
                let shared = Shared::default();
                let context = glib::MainContext::new();
                let end = glib::MainLoop::new(Some(&context), false);
                let (s, e) = (shared.clone(), end.clone());
                std::thread::spawn(move || {
                    if context.with_thread_default(|| serve(&s, &e)).is_err() {
                        warn!("Screen readers can't be served.");
                    }
                });
                self.shared = Some((shared, end));
            }
            (Some((_, end)), false) => {
                end.quit();
                self.shared = None;
                self.sorters.clear();
            }
            _ => {}
        }
    }

    /// Tells the screen readers about a key. Says whether it is only for them.
    pub fn key(&mut self, k: Key, locked: bool) -> bool {
        let Some((shared, _)) = &self.shared else { return false };
        let Ok(s) = shared.lock() else { return false };
        let (wishes, Some(bus)) = &*s else { return false };
        self.sorters.retain(|(c, _)| wishes.iter().any(|w| w.client == *c));
        let mut take = false;
        for w in wishes {
            let at = self.sorters.iter().position(|(c, _)| *c == w.client).unwrap_or_else(|| {
                self.sorters.push((w.client.clone(), Sorter::default()));
                self.sorters.len() - 1
            });
            let (tell, only) = self.sorters[at].1.key(w, k, Instant::now());
            take |= only;
            // What is typed at the lock screen is a password. The screen reader hears its own commands there.
            if tell && (only || !locked) {
                let what = (k.released, k.state, k.sym, k.letter, k.code as u16).to_variant();
                if let Err(e) = bus.emit_signal(Some(&w.client), PATH, INTERFACE, "KeyEvent", Some(&what)) {
                    warn!("A screen reader missed a key: {e}");
                }
            }
        }
        take
    }
}

fn serve(shared: &Shared, end: &glib::MainLoop) {
    let about = gio::DBusNodeInfo::for_xml(ABOUT).expect("it is written correctly");
    let info = about.lookup_interface(INTERFACE).expect("it is in there");
    let s = shared.clone();
    let owner = gio::bus_own_name(
        gio::BusType::Session,
        NAME,
        gio::BusNameOwnerFlags::REPLACE,
        move |bus, _| {
            if let Ok(mut s) = s.lock() {
                s.1 = Some(bus.clone());
            }
            // Whoever is gone wants nothing any more.
            let gone = s.clone();
            let watch = bus.subscribe_to_signal(
                Some("org.freedesktop.DBus"),
                Some("org.freedesktop.DBus"),
                Some("NameOwnerChanged"),
                None,
                None,
                gio::DBusSignalFlags::NONE,
                move |m| {
                    let name: String = m.parameters.child_value(0).get().unwrap_or_default();
                    let now: String = m.parameters.child_value(2).get().unwrap_or_default();
                    if let (true, Ok(mut s)) = (now.is_empty(), gone.lock()) {
                        s.0.retain(|w| w.client != name);
                    }
                },
            );
            // It lives as long as this connection.
            std::mem::forget(watch);
            let s = s.clone();
            let r = bus
                .register_object(PATH, &info)
                .method_call(move |_, client, _, _, method, args, call| {
                    let Some(client) = client else { return call.return_error(gio::DBusError::AccessDenied, "Who asks?") };
                    if let Ok(mut s) = s.lock() {
                        if !s.0.iter().any(|w| w.client == client) {
                            s.0.push(Wish { client: client.into(), ..Wish::default() });
                        }
                        let w = s.0.iter_mut().find(|w| w.client == client).expect("just added");
                        match method {
                            "GrabKeyboard" => w.all = true,
                            "UngrabKeyboard" => w.all = false,
                            "WatchKeyboard" => w.watch = true,
                            "UnwatchKeyboard" => w.watch = false,
                            _ => {
                                w.modifiers = args.child_value(0).get().unwrap_or_default();
                                w.strokes = args.child_value(1).get().unwrap_or_default();
                            }
                        }
                    }
                    call.return_value(None);
                })
                .build();
            if let Err(e) = r {
                warn!("Screen readers can't hear keys: {e}");
            }
        },
        |_, _| {},
        |_, _| warn!("Another program already gives keys to screen readers."),
    );
    end.run();
    gio::bus_unown_name(owner);
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSERT: u32 = 0xff63;
    const H: u32 = 0x68;

    fn press(sym: u32) -> Key {
        Key { released: false, state: 0, sym, letter: 0, code: sym & 0xff }
    }

    fn let_go(sym: u32) -> Key {
        Key { released: true, ..press(sym) }
    }

    fn orca() -> Wish {
        Wish { modifiers: vec![INSERT], strokes: vec![(H, 4)], ..Wish::default() }
    }

    #[test]
    fn a_command_is_only_for_the_screen_reader() {
        let (mut s, w, now) = (Sorter::default(), orca(), Instant::now());
        for k in [press(INSERT), press(H), let_go(H), let_go(INSERT)] {
            assert_eq!(s.key(&w, k, now), (true, true), "{k:?}");
        }
        assert_eq!(s.key(&w, press(H), now), (false, false), "alone it is a letter");
        assert_eq!(s.key(&w, let_go(H), now), (false, false));
    }

    #[test]
    fn two_taps_reach_the_program() {
        let (mut s, w, now) = (Sorter::default(), orca(), Instant::now());
        s.key(&w, press(INSERT), now);
        s.key(&w, let_go(INSERT), now);
        assert_eq!(s.key(&w, press(INSERT), now + TWICE / 2), (false, false));
        assert_eq!(s.key(&w, let_go(INSERT), now + TWICE / 2), (false, false));
        assert_eq!(s.key(&w, press(INSERT), now + TWICE), (true, true), "a third one is the first again");
        s.key(&w, let_go(INSERT), now + TWICE);
        assert_eq!(s.key(&w, press(INSERT), now + TWICE * 3), (true, true), "too late");
    }

    #[test]
    fn shortcuts_count_with_caps_lock_too() {
        let (mut s, w, now) = (Sorter::default(), orca(), Instant::now());
        assert_eq!(s.key(&w, Key { state: 4 | 2, ..press(H) }, now), (true, true));
        assert_eq!(s.key(&w, let_go(H), now), (true, true), "its release belongs to it");
        assert_eq!(s.key(&w, Key { state: 4 | 1, ..press(H) }, now), (false, false), "with Shift it is another one");
    }

    #[test]
    fn watching_takes_nothing_away() {
        let (mut s, now) = (Sorter::default(), Instant::now());
        let w = Wish { watch: true, ..Wish::default() };
        assert_eq!((s.key(&w, press(H), now), s.key(&w, let_go(H), now)), ((true, false), (true, false)));
        let w = Wish { all: true, ..Wish::default() };
        assert_eq!(s.key(&w, press(H), now), (true, true));
        // The grab ends while the key is held. The program never heard of it, so it doesn't hear of the release.
        assert_eq!(s.key(&Wish::default(), let_go(H), now), (true, true));
    }
}
