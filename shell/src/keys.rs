// SPDX-License-Identifier: GPL-3.0-or-later
//! A keyboard on the screen (SPEC section 13), for a touch screen or for somebody who can't use the real one.
//!
//! It shows what the user's own layout has on each key, and the compositor hears of the keys as if they came
//! from a real keyboard. So it works in every program, and shortcuts do too.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::{Property, State};
use gtk::{gdk, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_ipc::Request;
use iterum_ui::tr;

use crate::{panel, shell};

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

struct Keys {
    window: gtk::Window,
    letters: RefCell<Vec<(u32, gtk::Button)>>,
    /// Shift, Ctrl and the like wait for the next key.
    held: RefCell<Vec<(u32, gtk::Button)>>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Keys>>> = const { RefCell::new(None) };
}

/// Opens it, or closes it when it is there.
pub fn toggle() {
    if let Some(k) = OPEN.take() {
        k.window.destroy();
        return;
    }
    let s = shell();
    let window = panel::surface(&s.app, "keyboard", Layer::Top);
    window.set_monitor(panel::monitor(&s.desk.active_screen()).as_ref());
    window.set_anchor(Edge::Bottom, true);
    window.set_margin(Edge::Bottom, 8);
    // Windows make room, so that what is typed can be seen. It never takes the keyboard away from them.
    window.auto_exclusive_zone_enable();
    window.set_keyboard_mode(KeyboardMode::None);
    window.update_property(&[Property::Label(&tr("Keyboard"))]);
    window.add_css_class("bare");
    let me = Rc::new(Keys { window, letters: RefCell::default(), held: RefCell::default() });
    me.build();
    me.window.present();
    OPEN.set(Some(me));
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

impl Keys {
    fn build(self: &Rc<Self>) {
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
        let width = panel::monitor(&shell().desk.active_screen()).map_or(1024, |m| m.geometry().width());
        let key = (f64::from(width - 140) / 14.6).clamp(24.0, 62.0);
        for (before, middle, after) in rows {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            for (code, wide) in before.iter().chain(middle).chain(after) {
                line.append(&self.key(*code, (key * wide) as i32, (key * 0.82) as i32));
            }
            all.append(&line);
        }
        let close = iterum_ui::controls::icon_button("window-close-symbolic", &tr("Close the keyboard"));
        close.set_valign(gtk::Align::Start);
        close.connect_clicked(|_| toggle());
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.add_css_class("sheet");
        line.add_css_class("keys");
        line.append(&all);
        line.append(&close);
        self.window.set_child(Some(&line));
        self.relabel();
    }

    fn key(self: &Rc<Self>, code: u32, width: i32, height: i32) -> gtk::Button {
        let b = match word(code) {
            Some(w) => {
                let b = iterum_ui::controls::named_button(&w, &spoken(code).unwrap_or_else(|| w.clone()));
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
                    shell().desk.ask(&Request::Press { keys: vec![START] });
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
        shell().desk.ask(&Request::Press { keys });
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
