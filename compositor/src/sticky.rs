// SPDX-License-Identifier: GPL-3.0-or-later
//! Sticky keys (SPEC section 13): Ctrl, Alt and Shift stay pressed after a tap until the next key, for people
//! who press one key at a time. A second tap lets go of it again.
//!
//! The key with the logo is no part of it, because a tap on it opens the Start menu.

use smithay::backend::input::KeyState;
use smithay::input::keyboard::Keycode;

/// Left Ctrl, left Shift, right Shift, left Alt, right Ctrl, right Alt, as X counts keys.
const MODIFIERS: [u32; 6] = [37, 50, 62, 64, 105, 108];

#[derive(Debug, Default)]
pub struct Sticky {
    stuck: Vec<Keycode>,
    /// Pressed, and nothing else since.
    alone: Option<Keycode>,
}

type Keys = Vec<(Keycode, KeyState)>;

impl Sticky {
    /// What programs should hear of instead of this one key.
    pub fn step(&mut self, code: Keycode, state: KeyState) -> Keys {
        let pressed = state == KeyState::Pressed;
        if !MODIFIERS.contains(&code.raw()) {
            self.alone = None;
            let mut out = vec![(code, state)];
            if !pressed {
                out.extend(self.let_go());
            }
            return out;
        }
        if pressed {
            if let Some(i) = self.stuck.iter().position(|c| *c == code) {
                // The second tap. Its release is passed on, and ends what the first began.
                self.stuck.remove(i);
                self.alone = None;
                return vec![];
            }
            self.alone = Some(code);
        } else if self.alone.take() == Some(code) {
            self.stuck.push(code);
            return vec![];
        }
        vec![(code, state)]
    }

    /// After a key, a click, or when it is switched off.
    pub fn let_go(&mut self) -> Keys {
        self.stuck.drain(..).map(|c| (c, KeyState::Released)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u32 = 37;
    const SHIFT: u32 = 50;
    const C: u32 = 54;

    fn go(s: &mut Sticky, keys: &[(u32, bool)]) -> Vec<(u32, bool)> {
        keys.iter()
            .flat_map(|(c, on)| s.step(Keycode::new(*c), if *on { KeyState::Pressed } else { KeyState::Released }))
            .map(|(c, s)| (c.raw(), s == KeyState::Pressed))
            .collect()
    }

    #[test]
    fn one_key_after_the_other() {
        let mut s = Sticky::default();
        let tap = |c| [(c, true), (c, false)];
        let all: Vec<_> = [tap(CTRL), tap(SHIFT), tap(C)].concat();
        assert_eq!(go(&mut s, &all), [(CTRL, true), (SHIFT, true), (C, true), (C, false), (CTRL, false), (SHIFT, false)], "Ctrl+Shift+C");
        assert_eq!(go(&mut s, &tap(C)), tap(C), "and only once");
    }

    #[test]
    fn a_second_tap_lets_go() {
        let mut s = Sticky::default();
        assert_eq!(go(&mut s, &[(CTRL, true), (CTRL, false), (CTRL, true), (CTRL, false)]), [(CTRL, true), (CTRL, false)]);
        assert_eq!(go(&mut s, &[(C, true), (C, false)]), [(C, true), (C, false)]);
    }

    #[test]
    fn held_as_usual_it_changes_nothing() {
        let mut s = Sticky::default();
        let keys = [(CTRL, true), (C, true), (C, false), (CTRL, false)];
        assert_eq!(go(&mut s, &keys), keys);
        assert!(s.let_go().is_empty());
    }

    #[test]
    fn every_press_has_its_release() {
        // Whatever somebody types, no key may stay pressed for good.
        let mut seed = 5u32;
        let mut s = Sticky::default();
        let mut held = std::collections::BTreeSet::new();
        let mut down = std::collections::BTreeSet::new();
        for _ in 0..5000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let c = [CTRL, SHIFT, C, 55][(seed >> 16) as usize % 4];
            let on = down.insert(c) || !down.remove(&c);
            for (c, on) in go(&mut s, &[(c, on)]) {
                assert!(if on { held.insert(c) } else { held.remove(&c) }, "{c} twice");
            }
        }
        for c in down.clone() {
            for (c, _) in go(&mut s, &[(c, false)]) {
                held.remove(&c);
            }
        }
        for (c, _) in s.let_go() {
            held.remove(&c.raw());
        }
        assert!(held.is_empty(), "{held:?}");
    }
}
