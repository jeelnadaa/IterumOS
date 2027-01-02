// SPDX-License-Identifier: GPL-3.0-or-later
//! Hands that work behind everything (SPEC section 14: "In the background it can work on a hidden desktop of its own").
//!
//! They are a seat of their own, as if a second person sat at this PC with another mouse and another keyboard. So a window
//! on the hidden desktop can have the keyboard while the person goes on typing in theirs, and nobody takes it away from the
//! other. The seat is made when it is needed for the first time.

use std::time::Duration;

use iterum_ipc::Hit;
use smithay::backend::input::{Axis, AxisSource, ButtonState, InputTime, KeyState};
use smithay::desktop::WindowSurfaceType;
use smithay::input::Seat;
use smithay::input::keyboard::{FilterResult, ModifiersState, XkbConfig};
use smithay::input::pointer::{AxisFrame, ButtonEvent, MotionEvent};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, SERIAL_COUNTER};

use crate::state::State;

/// How long a program may take to open its window.
const WAITS: Duration = Duration::from_secs(20);
/// Programs draw and answer only if they are told that it is time for the next picture. Nobody sees these windows, so ten
/// times a second is enough.
const AWAKE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Behind {
    seat: Option<Seat<State>>,
    /// Programs whose next window belongs here, the desktop, and until when.
    expected: Vec<(String, String, Duration)>,
    awake: bool,
}

impl State {
    pub fn expect_behind(&mut self, app: String, desktop: String) {
        let until = self.now() + WAITS;
        // Before the program starts, so that it knows from the beginning that there is a second mouse and keyboard.
        let _ = self.hands_behind();
        self.behind.expected.push((app.to_lowercase(), desktop, until));
    }

    /// A window is about to open. Puts it behind everything if somebody waits for it there.
    pub fn put_behind(&mut self, id: u64) {
        let now = self.now();
        self.behind.expected.retain(|e| e.2 > now);
        let Some(w) = self.win(id) else { return };
        // Dialogs of a window that is there already belong to it, and came after it.
        let parent = w.parent.and_then(|p| self.win(p)).filter(|p| p.behind).map(|p| p.hidden.clone());
        let app = w.app.to_lowercase();
        let found = self.behind.expected.iter().position(|e| e.0 == app);
        let to = match (parent, found) {
            (Some(hidden), _) => hidden,
            (None, Some(i)) => Some(self.behind.expected.remove(i).1),
            (None, None) => return,
        };
        if let Some(w) = self.win_mut(id) {
            w.behind = true;
            w.hidden = to;
        }
    }

    /// Lets the programs there go on, for as long as there are any.
    pub fn keep_behind_awake(&mut self) {
        if !std::mem::replace(&mut self.behind.awake, true) {
            self.wake_behind();
        }
    }

    fn wake_behind(&mut self) {
        let now = self.now();
        let mut any = false;
        for w in self.windows.iter().filter(|w| w.behind) {
            any = true;
            // One that is looked at gets its pictures like all others.
            if !self.is_visible(w)
                && let Some(o) = self.screen(&w.screen).map(|s| s.output.clone())
            {
                w.window.send_frame(&o, now, None, |_, _| Some(o.clone()));
            }
        }
        self.behind.awake = any;
        if any {
            let _ = self.dh.flush_clients();
            self.after(AWAKE, Self::wake_behind);
        }
    }

    fn hands_behind(&mut self) -> Option<Seat<Self>> {
        if self.behind.seat.is_none() {
            let mut seat = self.seats.new_wl_seat(&self.dh, "behind");
            seat.add_pointer();
            // The same letters as on the real keyboard, so that shortcuts mean the same.
            let set = self.set.keyboard.clone();
            let rules = XkbConfig {
                layout: &set.layout,
                variant: &set.variant,
                options: (!set.options.is_empty()).then(|| set.options.clone()),
                ..XkbConfig::default()
            };
            seat.add_keyboard(rules, 500, 30).ok()?;
            self.behind.seat = Some(seat);
        }
        self.behind.seat.clone()
    }

    fn surface_behind(&self, id: u64) -> Result<WlSurface, &'static str> {
        if self.lock.active {
            return Err("The PC is locked.");
        }
        let w = self.win(id).ok_or("This window isn't there any more.")?;
        if w.behind { Ok(w.surface().clone()) } else { Err("This window belongs to the person.") }
    }

    /// Gives a window there the keyboard. A dialog in front of it has it first.
    fn focus_behind(&mut self, id: u64) -> Result<Seat<Self>, &'static str> {
        let surface = self.surface_behind(id)?;
        let seat = self.hands_behind().ok_or("There is no second keyboard.")?;
        if let Some(k) = seat.get_keyboard()
            && k.current_focus().as_ref() != Some(&surface)
        {
            k.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
            if let Some(w) = self.win(id) {
                w.toplevel().with_pending_state(|s| {
                    s.states.set(smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State::Activated);
                });
                w.toplevel().send_pending_configure();
            }
        }
        Ok(seat)
    }

    pub fn point_behind(&mut self, id: u64, at: Point<f64, Logical>, what: Hit) -> Result<(), &'static str> {
        let seat = self.focus_behind(id)?;
        let pointer = seat.get_pointer().ok_or("There is no second mouse.")?;
        let under = |s: &Self, at: Point<f64, Logical>| {
            let w = s.win(id)?;
            let inside = at + w.window.geometry().loc.to_f64();
            w.window
                .surface_under(inside, WindowSurfaceType::ALL)
                .map(|(surface, o)| (surface, o.to_f64() - w.window.geometry().loc.to_f64()))
        };
        let go = |s: &mut Self, at: Point<f64, Logical>| {
            let focus = under(s, at);
            pointer.motion(s, focus, &MotionEvent { location: at, serial: SERIAL_COUNTER.next_serial(), time: InputTime::now() });
            pointer.frame(s);
        };
        let button = |s: &mut Self, button: u32, state: ButtonState| {
            pointer.button(s, &ButtonEvent { button, state, serial: SERIAL_COUNTER.next_serial(), time: InputTime::now() });
            pointer.frame(s);
        };
        go(self, at);
        match what {
            Hit::Click { button: b, times } => {
                let b = [0x110, 0x112, 0x111][usize::from(b.clamp(1, 3)) - 1];
                for _ in 0..times.clamp(1, 3) {
                    button(self, b, ButtonState::Pressed);
                    button(self, b, ButtonState::Released);
                }
            }
            Hit::Drag { x, y } => {
                button(self, 0x110, ButtonState::Pressed);
                // Nobody watches, so it needn't look like a hand. But programs want to see more than one step.
                for i in 1..=8 {
                    let k = f64::from(i) / 8.0;
                    go(self, (at.x + (x - at.x) * k, at.y + (y - at.y) * k).into());
                }
                button(self, 0x110, ButtonState::Released);
            }
            Hit::Scroll { down, across } => {
                let mut frame = AxisFrame::new(InputTime::now()).source(AxisSource::Wheel);
                for (a, v) in [(Axis::Horizontal, across.clamp(-50.0, 50.0)), (Axis::Vertical, down.clamp(-50.0, 50.0))] {
                    if v != 0.0 {
                        frame = frame.value(a, v * 15.0).v120(a, (v * 120.0) as i32);
                    }
                }
                pointer.axis(self, frame);
                pointer.frame(self);
            }
        }
        Ok(())
    }

    pub fn keys_behind(&mut self, id: u64, keys: &str) -> Result<(), &'static str> {
        let combo = iterum_schema::keys::parse(keys).map_err(|_| "These are no keys.")?;
        let seat = self.focus_behind(id)?;
        let k = seat.get_keyboard().ok_or("There is no second keyboard.")?;
        let code = self.code_of(&k, &combo.key).ok_or("This key isn't on the keyboard.")?;
        let [logo, ctrl, alt, shift] = combo.modifiers;
        k.set_modifier_state(ModifiersState { logo, ctrl, alt, shift, ..ModifiersState::default() });
        k.advertise_modifier_state(self);
        for state in [KeyState::Pressed, KeyState::Released] {
            k.input::<(), _>(self, code, state, SERIAL_COUNTER.next_serial(), InputTime::now(), |_, _, _| FilterResult::Forward);
        }
        k.set_modifier_state(ModifiersState::default());
        k.advertise_modifier_state(self);
        Ok(())
    }
}
