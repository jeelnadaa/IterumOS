// SPDX-License-Identifier: GPL-3.0-or-later
//! What is different for one single keyboard, mouse or pen (SPEC section 4, "Devices and everyday settings").

use std::collections::HashMap;
use std::time::Instant;

use iterum_components::Device as Own;
use smithay::backend::input::{ButtonState, InputTime, KeyState, Keycode};

use crate::rules::matches;
use crate::state::State;

/// The layout of a program that types with a virtual keyboard. No layout of the user's has this name.
pub const OF_A_PROGRAM: &str = "\0program";
/// What smithay calls the one device of a window.
const NESTED: &str = "winit virtual input";

#[derive(Debug, Default)]
pub struct Devices {
    /// Keys and buttons that are down as another one: the device, its own key, and what it became.
    turned: Vec<(String, u32, Option<u32>)>,
    used: HashMap<String, Instant>,
    /// Where a pen that works as a mouse was last.
    pub pen: Option<(f64, f64)>,
    /// Whose keyboard layout is in use, or nothing for the one of everybody.
    pub layout: Option<String>,
}

impl Devices {
    /// What a key or button becomes. When it goes up it is what it was when it went down, also if the settings changed
    /// meanwhile, or it would stay down for good.
    fn turn(&mut self, own: Option<&Own>, device: &str, code: u32, down: bool) -> Option<u32> {
        if let Some(i) = self.turned.iter().position(|t| t.1 == code && t.0 == device) {
            let to = self.turned[i].2;
            if !down {
                self.turned.swap_remove(i);
            }
            return to;
        }
        let to = own.and_then(|o| o.changes().into_iter().find(|c| c.0 == code)).map_or(Some(code), |c| c.1);
        if down && to != Some(code) {
            self.turned.push((device.into(), code, to));
        }
        to
    }

    pub fn ago(&self, device: &str) -> Option<u64> {
        self.used.get(device).map(|t| t.elapsed().as_millis() as u64)
    }
}

/// How a pen that presses with this force counts, from 0 to 1.
pub fn pressed(force: f64, own: Option<&Own>) -> f64 {
    let get = |f: fn(&Own) -> Option<f64>, or: f64| own.and_then(f).unwrap_or(or);
    let (from, to) = (get(|o| o.lightest, 0.0), get(|o| o.heaviest, 1.0));
    let part = ((force - from) / (to - from).max(0.01)).clamp(0.0, 1.0);
    part.powf(2f64.powf(-get(|o| o.softness, 0.0) * 1.5))
}

/// Where a pen or finger points, when it is at this place of the tablet. Both as shares, from 0 to 1.
pub fn placed((x, y): (f64, f64), own: Option<&Own>) -> (f64, f64) {
    use iterum_components::{Rotation, area};
    let Some(own) = own else { return (x, y) };
    let (x, y) = match own.turn.unwrap_or(Rotation::Normal) {
        Rotation::Normal => (x, y),
        Rotation::Left => (y, 1.0 - x),
        Rotation::Half => (1.0 - x, 1.0 - y),
        Rotation::Right => (1.0 - y, x),
        Rotation::Flipped => (1.0 - x, y),
    };
    let of = |t: &Option<String>| t.as_deref().and_then(area).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (from, to) = (of(&own.tablet_area), of(&own.screen_area));
    let on = |v: f64, i: usize| to[i] + ((v - from[i]) / from[i + 2]).clamp(0.0, 1.0) * to[i + 2];
    (on(x, 0), on(y, 1))
}

impl State {
    pub fn own(&self, device: &str) -> Option<&Own> {
        self.set.devices.devices.iter().find(|x| matches(&x.name, device))
    }

    pub fn device_used(&mut self, device: &str) {
        if let Some(t) = self.input.own.used.get_mut(device) {
            *t = Instant::now();
        } else {
            self.input.own.used.insert(device.into(), Instant::now());
        }
    }

    /// A key or button of a device of its own. Keys can become buttons, and the other way round.
    pub fn device_pressed(&mut self, device: &str, code: u32, down: bool, time: InputTime) {
        self.device_used(device);
        let own = self.set.devices.devices.iter().find(|x| matches(&x.name, device));
        let layout = own.and_then(|o| o.layout.clone()).map(|_| device.to_string());
        let Some(to) = self.input.own.turn(own, device, code, down) else { return };
        if (0x110..0x160).contains(&to) {
            return self.pointer_button(to, if down { ButtonState::Pressed } else { ButtonState::Released }, time);
        }
        // Letters are those of the keyboard in use. In the middle of a shortcut nothing changes.
        if down && layout != self.input.own.layout && !self.input.held.contains(&true) {
            self.take_layout(layout);
        }
        self.key(Keycode::new(to + 8), if down { KeyState::Pressed } else { KeyState::Released }, time);
    }

    /// Inside a window of another desktop there is one device for everything.
    pub fn nested_device(&self) -> Option<iterum_ipc::Device> {
        matches!(self.backend, crate::backend::Backend::Window(_)).then(|| iterum_ipc::Device {
            name: NESTED.into(),
            kinds: vec!["keyboard".into(), "pointer".into()],
            ago: self.input.own.ago(NESTED),
        })
    }

    /// Takes the layout of another keyboard, or with `None` the one of everybody. What is locked, such as the numbers,
    /// stays so, and so does the language that was chosen.
    pub fn take_layout(&mut self, of: Option<String>) {
        let Some(k) = self.seat.get_keyboard() else { return };
        let before = k.modifier_state();
        self.input.own.layout = of;
        self.apply_keyboard();
        let mut now = k.modifier_state();
        (now.caps_lock, now.num_lock) = (before.caps_lock, before.num_lock);
        k.set_modifier_state(now);
        self.input.set_leds(k.led_state());
        let language = self.input_layout as u32;
        if self.input.own.layout.is_none() && language > 0 {
            k.with_xkb_state(self, |mut x| x.set_layout(smithay::input::keyboard::Layout(language)));
        }
    }

    /// A program types with a layout of its own. The user's comes back with their next key.
    pub fn layout_of_program(&mut self) {
        self.input.own.layout = Some(OF_A_PROGRAM.into());
    }

    /// The screen a pen or a touch screen belongs to.
    pub fn screen_for(&self, device: &str) -> Option<&crate::screens::Screen> {
        let wanted = self.own(device).and_then(|o| o.screen.as_ref());
        wanted
            .and_then(|w| self.screens.iter().find(|s| matches(w, &s.name) || matches(w, &s.output.description())))
            .or_else(|| self.screens.iter().find(|s| s.name.starts_with("eDP")))
            .or(self.screens.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(change: &[&str]) -> Own {
        Own { change: change.iter().map(ToString::to_string).collect(), ..Own::default() }
    }

    #[test]
    fn a_key_goes_up_as_what_it_went_down() {
        let mut d = Devices::default();
        let caps = own(&["CapsLock=Ctrl", "F1=Nothing"]);
        assert_eq!(d.turn(Some(&caps), "a", 58, true), Some(29));
        assert_eq!(d.turn(Some(&caps), "b", 30, true), Some(30));
        // The setting is gone before the finger is.
        assert_eq!(d.turn(None, "a", 58, false), Some(29));
        assert_eq!(d.turn(None, "a", 58, true), Some(58));
        assert_eq!((d.turn(Some(&caps), "a", 59, true), d.turn(Some(&caps), "a", 59, false)), (None, None));
        // Another keyboard has keys of its own.
        assert_eq!(d.turn(Some(&caps), "a", 58, true), Some(29));
        assert_eq!(d.turn(None, "b", 58, true), Some(58));
        assert_eq!(d.turn(None, "b", 58, false), Some(58));
        assert_eq!(d.turned.len(), 1);
    }

    #[test]
    fn a_pen_presses_as_its_owner_wants() {
        let pen = |softness, lightest, heaviest| Own { softness, lightest, heaviest, ..Own::default() };
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        near(pressed(0.4, None), 0.4);
        for s in [-1.0, 0.0, 0.6, 1.0] {
            let p = pen(Some(s), None, None);
            near(pressed(0.0, Some(&p)), 0.0);
            near(pressed(1.0, Some(&p)), 1.0);
        }
        assert!(pressed(0.4, Some(&pen(Some(1.0), None, None))) > 0.6);
        assert!(pressed(0.4, Some(&pen(Some(-1.0), None, None))) < 0.2);
        let p = pen(None, Some(0.2), Some(0.6));
        for (force, want) in [(0.1, 0.0), (0.2, 0.0), (0.4, 0.5), (0.6, 1.0), (1.0, 1.0)] {
            near(pressed(force, Some(&p)), want);
        }
        // Nonsense in a file does no harm.
        assert!(pressed(0.5, Some(&pen(None, Some(0.9), Some(0.1)))).is_finite());
    }

    #[test]
    fn a_part_of_the_tablet_is_a_part_of_the_screen() {
        use iterum_components::Rotation;
        let t = |s: &str| Some(s.to_string());
        let near = |a: (f64, f64), b: (f64, f64)| assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} {b:?}");
        near(placed((0.3, 0.7), None), (0.3, 0.7));
        let o = Own { tablet_area: t("50 0 50 50"), screen_area: t("0 50 100 50"), ..Own::default() };
        near(placed((0.5, 0.0), Some(&o)), (0.0, 0.5));
        near(placed((0.75, 0.25), Some(&o)), (0.5, 0.75));
        near(placed((0.1, 0.9), Some(&o)), (0.0, 1.0));
        for bad in ["", "1 2 3", "50 0 60 10", "0 0 0 0", "a b c d"] {
            near(placed((0.3, 0.7), Some(&Own { tablet_area: t(bad), ..Own::default() })), (0.3, 0.7));
        }
        // A quarter to the left and one to the right is where it was.
        let turned = |r| Own { turn: Some(r), ..Own::default() };
        near(placed(placed((0.2, 0.9), Some(&turned(Rotation::Left))), Some(&turned(Rotation::Right))), (0.2, 0.9));
    }
}
