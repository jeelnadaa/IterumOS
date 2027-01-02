// SPDX-License-Identifier: GPL-3.0-or-later
//! Decides what a key press does. No Wayland here, so every rule can be tested.

use iterum_components::{Bind, Trigger};
use iterum_schema::keys::{self, Combo};

/// The modifiers that are held: Super, Ctrl, Alt, Shift.
pub type Held = [bool; 4];

#[derive(Debug, Default)]
pub struct Binds {
    all: Vec<(Combo, Bind)>,
    pub mode: String,
    /// A modifier went down and nothing else has happened since.
    alone: Option<usize>,
    /// Keys whose press was used, so their release isn't given to the program.
    used: Vec<u32>,
    /// Keys that are down, with their name and what was held with them. Many people let go of Super before the other key, and
    /// the end of a shortcut is still its end.
    down: Vec<(u32, String, Held)>,
    /// Waiting to see if a key is held long enough.
    waiting: Option<(u32, Bind)>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Decision {
    pub run: Vec<Bind>,
    /// The program doesn't get the key.
    pub swallow: bool,
    /// Start a timer and call [`Binds::held_long`] with this key.
    pub wait_for: Option<u32>,
    /// Do it again while the key stays down.
    pub repeat: bool,
}

/// What else decides whether a shortcut works.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    /// The screen is locked.
    pub locked: bool,
    /// The program asked for all keys.
    pub grabbed: bool,
}

const SHIFT: usize = 3;

impl Binds {
    pub fn set(&mut self, binds: Vec<Bind>) {
        self.all = binds.into_iter().filter_map(|b| Some((keys::parse(&b.keys).ok()?, b))).collect();
        if !self.mode.is_empty() && !self.all.iter().any(|(_, b)| b.mode == self.mode) {
            self.mode.clear();
        }
    }

    fn find(&self, held: Held, key: &str, on: Trigger, cx: Context) -> Vec<Bind> {
        let fits = |(c, b): &&(Combo, Bind)| {
            b.on == on
                && b.mode == self.mode
                && c.key == key
                && c.modifiers == held
                && (!cx.locked || b.locked)
                && (!cx.grabbed || b.always)
        };
        self.all.iter().filter(fits).map(|(_, b)| b.clone()).collect()
    }

    /// `name` is the key in our spelling, or a modifier's name.
    pub fn press(&mut self, code: u32, name: &str, held: Held, cx: Context) -> Decision {
        self.waiting = None;
        if let Some(m) = keys::MODIFIERS.iter().position(|m| *m == name) {
            // Only a modifier pressed by itself counts, not Ctrl then Super.
            let others = held.iter().enumerate().any(|(i, h)| *h && i != m);
            self.alone = (!others).then_some(m);
            return Decision::default();
        }
        self.alone = None;
        self.down.retain(|(c, ..)| *c != code);
        self.down.push((code, name.into(), held));
        let mut run = self.find(held, name, Trigger::Press, cx);
        let release = self.find(held, name, Trigger::Release, cx);
        let long = self.find(held, name, Trigger::LongPress, cx);
        // "Super++" is Super and the plus key, which needs Shift on many keyboards.
        if run.is_empty() && held[SHIFT] && name.chars().count() == 1 && !name.chars().all(char::is_alphanumeric) {
            let mut without = held;
            without[SHIFT] = false;
            run = self.find(without, name, Trigger::Press, cx);
        }
        let any = !(run.is_empty() && release.is_empty() && long.is_empty());
        let swallow = any && !run.iter().chain(&release).chain(&long).any(|b| b.pass);
        if swallow && !self.used.contains(&code) {
            self.used.push(code);
        }
        let mut decision = Decision { swallow, repeat: run.iter().any(|b| b.repeat), run, wait_for: None };
        if let Some(b) = long.into_iter().next() {
            // A short press of the same key still does its own thing, on release.
            self.waiting = Some((code, b));
            decision.wait_for = Some(code);
        }
        decision
    }

    pub fn release(&mut self, code: u32, name: &str, held: Held, cx: Context) -> Decision {
        let swallow = self.used.iter().position(|u| *u == code).map(|i| self.used.swap_remove(i)).is_some();
        self.waiting = self.waiting.take().filter(|(c, _)| *c != code);
        if let Some(m) = keys::MODIFIERS.iter().position(|m| *m == name) {
            let alone = self.alone.take() == Some(m);
            let mut only = [false; 4];
            only[m] = true;
            let run = if alone { self.find(only, "", Trigger::Release, cx) } else { vec![] };
            // The program saw the modifier go down, so it must see it come up.
            return Decision { run, swallow: false, ..Decision::default() };
        }
        let begun = self.down.iter().position(|(c, ..)| *c == code).map(|i| self.down.swap_remove(i));
        let (name, held) = begun.as_ref().map_or((name, held), |(_, n, h)| (n.as_str(), *h));
        Decision { run: self.find(held, name, Trigger::Release, cx), swallow, ..Decision::default() }
    }

    /// The key is still down after the waiting time.
    pub fn held_long(&mut self, code: u32) -> Option<Bind> {
        self.waiting.take_if(|(c, _)| *c == code).map(|(_, b)| b)
    }

    /// The mouse was used, so a held modifier is not alone any more.
    pub fn disturb(&mut self) {
        self.alone = None;
    }
}

/// The name of a key from the keyboard, in our spelling.
pub fn key_name(xkb_name: &str, character: Option<char>) -> Option<String> {
    let modifier = match xkb_name {
        "Super_L" | "Super_R" => "Super",
        "Control_L" | "Control_R" => "Ctrl",
        "Alt_L" | "Alt_R" | "Meta_L" | "Meta_R" => "Alt",
        "Shift_L" | "Shift_R" => "Shift",
        _ => "",
    };
    if !modifier.is_empty() {
        return Some(modifier.into());
    }
    keys::from_keysym(xkb_name, character)
}

#[cfg(test)]
mod tests {
    use iterum_components::Action;

    use super::*;

    const NONE: Held = [false; 4];
    const SUPER: Held = [true, false, false, false];
    const SUPER_SHIFT: Held = [true, false, false, true];

    fn bind(keys: &str, action: Action) -> Bind {
        Bind { keys: keys.into(), action, ..Default::default() }
    }

    fn all() -> Binds {
        let mut b = Binds::default();
        b.set(vec![
            Bind { on: Trigger::Release, ..bind("Super", Action::StartMenu) },
            bind("Super+E", Action::Open),
            bind("Super++", Action::Zoom),
            Bind { locked: true, ..bind("XF86AudioMute", Action::VolumeMute) },
            Bind { mode: "resize".into(), ..bind("Left", Action::Resize) },
            Bind { on: Trigger::LongPress, ..bind("Super+Q", Action::ForceQuit) },
            bind("Super+Q", Action::Close),
            Bind { always: true, ..bind("Ctrl+Alt+Delete", Action::PowerMenu) },
            Bind { pass: true, ..bind("Super+P", Action::MediaPlay) },
        ]);
        b
    }

    fn actions(d: &Decision) -> Vec<Action> {
        d.run.iter().map(|b| b.action).collect()
    }

    #[test]
    fn super_alone_opens_start_but_not_after_a_shortcut() {
        let cx = Context::default();
        let mut b = all();
        assert_eq!(b.press(133, "Super", NONE, cx), Decision::default());
        assert_eq!(actions(&b.release(133, "Super", SUPER, cx)), [Action::StartMenu]);
        // Super+E must not open Start when Super comes up.
        b.press(133, "Super", NONE, cx);
        let d = b.press(26, "E", SUPER, cx);
        assert_eq!((actions(&d), d.swallow), (vec![Action::Open], true));
        assert!(b.release(26, "E", SUPER, cx).swallow, "the program never sees half a key press");
        assert_eq!(actions(&b.release(133, "Super", SUPER, cx)), []);
        // Super and a key that isn't a shortcut: still not alone.
        b.press(133, "Super", NONE, cx);
        assert!(!b.press(53, "X", SUPER, cx).swallow);
        assert_eq!(actions(&b.release(133, "Super", SUPER, cx)), []);
        // Super and a mouse drag.
        b.press(133, "Super", NONE, cx);
        b.disturb();
        assert_eq!(actions(&b.release(133, "Super", SUPER, cx)), []);
        // Ctrl then Super.
        b.press(133, "Super", [false, true, false, false], cx);
        assert_eq!(actions(&b.release(133, "Super", [true, true, false, false], cx)), []);
    }

    #[test]
    fn a_shortcut_ends_when_its_key_is_let_go_in_any_order() {
        let mut b = Binds::default();
        b.set(vec![Bind { on: Trigger::Release, ..bind("Super+J", Action::Lock) }]);
        let cx = Context::default();
        b.press(133, "Super", NONE, cx);
        assert!(b.press(44, "J", SUPER, cx).swallow);
        assert_eq!(actions(&b.release(44, "J", SUPER, cx)), [Action::Lock], "the key first");
        b.press(44, "J", SUPER, cx);
        b.release(133, "Super", SUPER, cx);
        assert_eq!(actions(&b.release(44, "J", NONE, cx)), [Action::Lock], "Super first");
        // A letter that was typed is no shortcut, even if Super comes along before it is let go.
        b.press(44, "J", NONE, cx);
        assert_eq!(actions(&b.release(44, "J", SUPER, cx)), []);
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let mut b = all();
        let cx = Context::default();
        assert_eq!(actions(&b.press(26, "E", NONE, cx)), []);
        assert_eq!(actions(&b.press(26, "E", SUPER_SHIFT, cx)), []);
        assert_eq!(actions(&b.press(21, "+", SUPER_SHIFT, cx)), [Action::Zoom], "plus needs Shift on many keyboards");
        assert_eq!(actions(&b.press(21, "+", SUPER, cx)), [Action::Zoom]);
    }

    #[test]
    fn lock_screen_and_grabs() {
        let mut b = all();
        let locked = Context { locked: true, ..Default::default() };
        assert_eq!(actions(&b.press(26, "E", SUPER, locked)), []);
        assert_eq!(actions(&b.press(121, "XF86AudioMute", NONE, locked)), [Action::VolumeMute]);
        assert_eq!(b.release(133, "Super", SUPER, locked), Decision::default());
        let grabbed = Context { grabbed: true, ..Default::default() };
        assert_eq!(actions(&b.press(26, "E", SUPER, grabbed)), []);
        assert_eq!(actions(&b.press(119, "Delete", [false, true, true, false], grabbed)), [Action::PowerMenu]);
    }

    #[test]
    fn modes_replace_the_normal_shortcuts() {
        let mut b = all();
        let cx = Context::default();
        assert_eq!(actions(&b.press(113, "Left", NONE, cx)), []);
        b.mode = "resize".into();
        assert_eq!(actions(&b.press(113, "Left", NONE, cx)), [Action::Resize]);
        assert_eq!(actions(&b.press(26, "E", SUPER, cx)), []);
        b.set(vec![bind("Super+E", Action::Open)]);
        assert_eq!(b.mode, "", "nobody gets stuck in a mode that no longer exists");
    }

    #[test]
    fn long_press_and_pass() {
        let mut b = all();
        let cx = Context::default();
        let d = b.press(24, "Q", SUPER, cx);
        assert_eq!((actions(&d), d.wait_for), (vec![Action::Close], Some(24)));
        assert_eq!(b.held_long(24).unwrap().action, Action::ForceQuit);
        b.press(24, "Q", SUPER, cx);
        b.release(24, "Q", SUPER, cx);
        assert!(b.held_long(24).is_none(), "let go in time");
        let d = b.press(33, "P", SUPER, cx);
        assert_eq!((actions(&d), d.swallow), (vec![Action::MediaPlay], false));
    }

    #[test]
    fn key_names() {
        for (xkb, c, want) in [
            ("e", Some('e'), "E"),
            ("Escape", Some('\u{1b}'), "Esc"),
            ("Prior", None, "PageUp"),
            ("Page_Down", None, "PageDown"),
            ("space", Some(' '), "Space"),
            ("period", Some('.'), "."),
            ("plus", Some('+'), "+"),
            ("Return", Some('\r'), "Enter"),
            ("F5", None, "F5"),
            ("XF86AudioMute", None, "XF86AudioMute"),
            ("Super_L", None, "Super"),
            ("Print", None, "Print"),
            ("odiaeresis", Some('ö'), "Ö"),
            ("KP_Enter", Some('\r'), "KP_Enter"),
            ("Delete", Some('\u{7f}'), "Delete"),
            ("BackSpace", Some('\u{8}'), "Backspace"),
            ("Tab", Some('\t'), "Tab"),
            ("ISO_Left_Tab", None, "Tab"),
            ("Left", None, "Left"),
        ] {
            assert_eq!(key_name(xkb, c).as_deref(), Some(want), "{xkb}");
        }
    }
}
