// SPDX-License-Identifier: GPL-3.0-or-later
//! The keys of the keyboard on the screen (SPEC section 13), for the desktop and for the login.
//!
//! It shows what the user's own layout has on each key. Whoever shows it presses the keys.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::State;
use gtk::{gdk, prelude::*};

use crate::tr;

/// A key by its number, which is the same on every layout, and how wide it is compared to a letter.
type Row = &'static [(u32, f64)];

const fn letters<const N: usize>(first: u32) -> [(u32, f64); N] {
    let mut all = [(0, 1.0); N];
    let mut i = 0;
    while i < N {
        all[i].0 = first + i as u32;
        i += 1;
    }
    all
}

const SHIFT: u32 = 50;
const CTRL: u32 = 37;
const ALT: u32 = 64;
const ALT_GR: u32 = 108;
const START: u32 = 133;
const NUMBERS: [(u32, f64); 12] = letters(10);
const UPPER: [(u32, f64); 12] = letters(24);
const MIDDLE: [(u32, f64); 11] = letters(38);
const LOWER: [(u32, f64); 10] = letters(52);

/// The keys with a word on them, and what the word is.
fn word(code: u32) -> Option<String> {
    Some(match code {
        9 => "Esc".into(),
        22 => "⌫".into(),
        23 => "⇥".into(),
        36 => "⏎".into(),
        SHIFT => "⇧".into(),
        CTRL => "Ctrl".into(),
        ALT => "Alt".into(),
        ALT_GR => "AltGr".into(),
        START => "❖".into(),
        65 => " ".into(),
        111 => "↑".into(),
        113 => "←".into(),
        114 => "→".into(),
        116 => "↓".into(),
        119 => "Del".into(),
        _ => return None,
    })
}

/// What a screen reader says for the keys with a sign.
fn spoken(code: u32) -> Option<String> {
    Some(match code {
        22 => tr("Backspace"),
        23 => tr("Tab"),
        36 => tr("Enter"),
        SHIFT => tr("Shift"),
        START => tr("Start key"),
        65 => tr("Space"),
        111 => tr("Up"),
        113 => tr("Left"),
        114 => tr("Right"),
        116 => tr("Down"),
        119 => tr("Delete"),
        _ => return None,
    })
}

/// Keys that a field for text has to know by their number.
pub const BACKSPACE: u32 = 22;
pub const ENTER: u32 = 36;

pub struct TouchKeys {
    pub widget: gtk::Box,
    /// The keys by their numbers, and what they write, if they write something.
    send: Box<dyn Fn(Vec<u32>, Option<String>)>,
    letters: RefCell<Vec<(u32, gtk::Button)>>,
    /// Shift, Ctrl and the like wait for the next key.
    held: RefCell<Vec<(u32, gtk::Button)>>,
}

/// What a key writes with the user's layout.
fn label(code: u32, with: gdk::ModifierType) -> String {
    let Some(d) = gdk::Display::default() else { return String::new() };
    // The first layout is the one that is shown. A dead key, such as ´, has no letter of its own.
    let Some((key, ..)) = d.translate_key(code, with, 0) else { return String::new() };
    key.to_unicode().filter(|c| !c.is_control()).map_or_else(
        || key.name().map(|n| dead(&n)).unwrap_or_default(),
        |c| if with.contains(gdk::ModifierType::SHIFT_MASK) || c == 'ß' { c.to_string() } else { c.to_lowercase().collect() },
    )
}

fn dead(name: &str) -> String {
    match name {
        "dead_acute" => "´",
        "dead_grave" => "`",
        "dead_circumflex" => "^",
        "dead_tilde" => "~",
        "dead_diaeresis" => "¨",
        "dead_cedilla" => "¸",
        "dead_caron" => "ˇ",
        _ => "",
    }
    .into()
}

impl TouchKeys {
    /// For a screen of this width. `send` presses keys, and `close` is for the button that closes it.
    pub fn new(width: i32, send: impl Fn(Vec<u32>, Option<String>) + 'static, close: impl Fn() + 'static) -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        widget.add_css_class("sheet");
        widget.add_css_class("keys");
        let me = Rc::new(Self { widget, send: Box::new(send), letters: RefCell::default(), held: RefCell::default() });
        me.build(width, close);
        me
    }

    fn build(self: &Rc<Self>, width: i32, close: impl Fn() + 'static) {
        let all = gtk::Box::new(gtk::Orientation::Vertical, 5);
        all.set_halign(gtk::Align::Center);
        let rows: [(Row, Row, Row); 5] = [
            (&[(9, 1.0)], &NUMBERS, &[(22, 1.6)]),
            (&[(23, 1.4)], &UPPER, &[(119, 1.2)]),
            (&[(49, 1.0)], &MIDDLE, &[(51, 1.0), (36, 1.6)]),
            (&[(SHIFT, 1.4), (94, 1.0)], &LOWER, &[(111, 1.0), (SHIFT, 1.2)]),
            (&[(CTRL, 1.4), (START, 1.2), (ALT, 1.2)], &[(65, 6.6)], &[(ALT_GR, 1.2), (113, 1.0), (116, 1.0), (114, 1.0)]),
        ];
        // As large as the screen allows, but not larger than a finger needs.
        let key = (f64::from(width - 140) / 14.6).clamp(24.0, 62.0);
        for (before, middle, after) in rows {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            for (code, wide) in before.iter().chain(middle).chain(after) {
                line.append(&self.key(*code, (key * wide) as i32, (key * 0.82) as i32));
            }
            all.append(&line);
        }
        let shut = crate::controls::icon_button("window-close-symbolic", &tr("Close the keyboard"));
        shut.set_valign(gtk::Align::Start);
        shut.connect_clicked(move |_| close());
        self.widget.append(&all);
        self.widget.append(&shut);
        self.relabel();
    }

    fn key(self: &Rc<Self>, code: u32, width: i32, height: i32) -> gtk::Button {
        let b = match word(code) {
            Some(w) => {
                let b = crate::controls::named_button(&w, &spoken(code).unwrap_or_else(|| w.clone()));
                b.add_css_class("other");
                b
            }
            None => {
                let b = gtk::Button::new();
                self.letters.borrow_mut().push((code, b.clone()));
                b
            }
        };
        b.set_size_request(width, height);
        b.set_focusable(false);
        b.add_css_class("key");
        let weak = Rc::downgrade(self);
        b.connect_clicked(move |b| {
            if let Some(me) = weak.upgrade() {
                me.press(code, b);
            }
        });
        b
    }

    fn press(&self, code: u32, b: &gtk::Button) {
        if [SHIFT, CTRL, ALT, ALT_GR, START].contains(&code) {
            let mut held = self.held.borrow_mut();
            if let Some(i) = held.iter().position(|h| h.0 == code) {
                let (_, b) = held.remove(i);
                mark(&b, false);
                // Tapped twice, the key with the logo alone opens the Start menu, as on a real keyboard.
                if code == START {
                    (self.send)(vec![START], None);
                }
            } else {
                held.push((code, b.clone()));
                mark(b, true);
            }
            drop(held);
            self.relabel();
            return;
        }
        let mut keys: Vec<u32> = self.held.borrow().iter().map(|h| h.0).collect();
        keys.push(code);
        // With Ctrl and the like it is a command, and no letter.
        let plain = keys.iter().all(|k| [code, SHIFT, ALT_GR].contains(k));
        let text = if code == 65 {
            Some(" ".to_string())
        } else {
            self.letters.borrow().iter().find(|l| l.0 == code).and_then(|(_, b)| b.label()).map(Into::into)
        };
        (self.send)(keys, text.filter(|t: &String| plain && !t.is_empty()));
        for (_, b) in self.held.take() {
            mark(&b, false);
        }
        self.relabel();
    }

    fn relabel(&self) {
        let mut with = gdk::ModifierType::empty();
        for (code, _) in self.held.borrow().iter() {
            match *code {
                SHIFT => with |= gdk::ModifierType::SHIFT_MASK,
                // Where layouts keep their third letter.
                ALT_GR => with |= gdk::ModifierType::from_bits_retain(1 << 7),
                _ => {}
            }
        }
        for (code, b) in self.letters.borrow().iter() {
            b.set_label(&label(*code, with));
        }
    }
}

fn mark(b: &gtk::Button, on: bool) {
    if on {
        b.add_css_class("held")
    } else {
        b.remove_css_class("held")
    }
    b.update_state(&[State::Pressed(if on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False })]);
}
