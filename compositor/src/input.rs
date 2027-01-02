// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys, mouse, touchpad, touch and pen.

use std::time::Duration;

use iterum_components::{
    Acceleration, Action, AnimationStyle, Bind, ClickMethod, CmdKey, Event as Happening, FocusMouse, Moment, Motion, ScrollMethod, Side,
    TitleClick, WindowButton,
};
use smithay::backend::input::Device as _;
use smithay::backend::input::{
    AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent, GestureEndEvent, GesturePinchUpdateEvent as _,
    GestureSwipeUpdateEvent as _, InputBackend, InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    PointerMotionEvent, ProximityState, Switch, SwitchState, SwitchToggleEvent, TabletToolButtonEvent, TabletToolEvent,
    TabletToolProximityEvent, TabletToolTipEvent, TabletToolTipState, TouchEvent,
};
use smithay::desktop::{WindowSurfaceType, layer_map_for_output};
use smithay::input::keyboard::{FilterResult, Keycode, LedState, ModifiersState, XkbConfig, xkb};
use smithay::input::pointer::{
    AxisFrame, ButtonEvent, CursorIcon, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
    GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent, GestureSwipeUpdateEvent, MotionEvent, RelativeMotionEvent,
};
use smithay::input::tablet::TabletSeatTrait;
use smithay::input::touch::{DownEvent, MotionEvent as TouchMotion, UpEvent};
use smithay::reexports::input as libinput;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, SERIAL_COUNTER};
use smithay::wayland::input_method::InputMethodSeat;
use smithay::wayland::pointer_constraints::{PointerConstraint, with_pointer_constraint};
use smithay::wayland::shell::wlr_layer::{KeyboardInteractivity, Layer};
use smithay::wayland::text_input::TextInputSeat;
use smithay::wayland::virtual_keyboard::VirtualKeyboardBackend;
use tracing::{info, warn};

use crate::actions::Doing;
use crate::anim::{Slide, Tween};
use crate::binds::{Context, Held, key_name};
use crate::geometry::{Rect, Snap, rect};
use crate::grabs::Edges;
use crate::state::State;
use crate::windows::{Place, Win};

type Under = Option<(WlSurface, Point<f64, Logical>)>;

#[derive(Default)]
pub struct Input {
    sticky: crate::sticky::Sticky,
    pub own: crate::devices::Devices,
    /// What was under the pointer when it was last told.
    under: Under,
    /// Where the pointer was when it was last in the window with the focus.
    focus_from: Option<Point<f64, Logical>>,
    /// Keys of the keyboard on the screen that are down.
    screen_keys: Vec<Keycode>,
    screen_keys_end: Option<smithay::reexports::calloop::RegistrationToken>,
    /// Keys typed after a menu was asked for and before it is there. They belong to the menu.
    kept_keys: Option<Vec<(Keycode, KeyState, smithay::backend::input::InputTime)>>,
    /// Ends the waiting if no menu comes.
    keep_until: Option<smithay::reexports::calloop::RegistrationToken>,
    pub held: Held,
    /// Mouse buttons that are down, oldest first.
    pub buttons: Vec<u32>,
    pub devices: Vec<libinput::Device>,
    pub pointer_hint: Option<(WlSurface, Point<f64, Logical>)>,
    /// Where the window being dragged would go.
    pub snap_to: Option<Snap>,
    pub dragged_tile: Option<u64>,
    pub resized: (i32, i32),
    last_click: Option<(Duration, u64)>,
    /// The part of a frame the pointer is on, for highlighting.
    pub hover: Option<(u64, Part)>,
    /// A frame button that is held down.
    pub pressed: Option<(u64, WindowButton)>,
    swipe: Option<Swipe>,
    corner: Option<(usize, Duration, bool)>,
    /// Keys sent as Ctrl because Cmd was held.
    translated: Vec<Keycode>,
    leds: LedState,
    wheel: (f64, f64),
    screens_off: bool,
    /// Somebody else works, such as the assistant, and wants to know when the person takes over. How far the mouse moved.
    pub hand: Option<f64>,
    pub ignored: Vec<Keycode>,
}

#[derive(Clone, Copy, Debug)]
struct Swipe {
    fingers: u32,
    x: f64,
    y: f64,
    scale: f64,
    pinch: bool,
    /// Once it is clear that it leads to another desktop: whether the fingers go up or down, and not to a side.
    leads: Option<bool>,
    /// How far they went in the last moment, for a short flick.
    speed: (f64, f64),
}

impl Input {
    pub fn set_leds(&mut self, leds: LedState) {
        self.leds = leds;
        for d in &mut self.devices {
            d.led_update(leds.into());
        }
    }
}

/// What the pointer can be on, outside the program's own picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Title,
    Button(WindowButton),
    Edge(Edges),
    Tab(u64),
}

/// Places of the buttons in a title bar, for drawing and for clicks.
pub fn title_buttons(set: &iterum_components::TitleBar, bar: Rect) -> Vec<(WindowButton, Rect)> {
    use iterum_components::ButtonStyle;
    let n = set.buttons.len() as i32;
    let (w, edge) = match set.button_style {
        ButtonStyle::Flat => (46, 0),
        ButtonStyle::Circles => (23, 16),
        ButtonStyle::Shapes => (32, 10),
    };
    // Narrow windows get smaller buttons, so they never cover each other.
    let w = w.min((bar.size.w - 2 * edge) / n.max(1)).max(1);
    let start = match set.buttons_side {
        Side::Left => bar.loc.x + edge,
        Side::Right => bar.loc.x + bar.size.w - edge - n * w,
    };
    set.buttons.iter().enumerate().map(|(i, b)| (*b, rect(start + i as i32 * w, bar.loc.y, w, bar.size.h))).collect()
}

/// Programs where Ctrl+C means "stop", so copying needs Shift too.
pub fn is_terminal(app: &str) -> bool {
    let a = app.to_lowercase();
    ["terminal", "foot", "alacritty", "kitty", "konsole", "wezterm", "ghostty", "xterm", "ptyxis", "console"].iter().any(|t| a.contains(t))
}

impl State {
    pub fn activity(&mut self) {
        let seat = self.seat.clone();
        self.proto.idle_notify.notify_activity(&seat);
        self.idle_reset();
        if self.input.screens_off {
            self.screens_off(false);
        }
    }

    pub fn screens_off(&mut self, off: bool) {
        self.input.screens_off = off;
        self.backend_power(!off);
        if !off {
            self.redraw_all();
        }
    }

    pub fn input_event<B: InputBackend>(&mut self, event: InputEvent<B>) {
        match event {
            InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. } => {}
            _ => self.activity(),
        }
        if self.input.hand.is_some() && self.hand_takes_over(&event) {
            return;
        }
        match event {
            InputEvent::Keyboard { event } => {
                let code = event.key_code().raw().saturating_sub(8);
                self.device_pressed(&event.device().name(), code, event.state() == KeyState::Pressed, event.time());
            }
            InputEvent::PointerMotion { event } => self.pointer_moved::<B>(&event),
            InputEvent::PointerMotionAbsolute { event } => {
                if let Some(p) = self.absolute(&event) {
                    self.point_at(p, event.time());
                }
            }
            InputEvent::PointerButton { event } => {
                self.device_pressed(&event.device().name(), event.button_code(), event.state() == ButtonState::Pressed, event.time());
            }
            InputEvent::PointerAxis { event } => {
                self.device_used(&event.device().name());
                self.scroll::<B>(&event);
            }
            InputEvent::GestureSwipeBegin { event } => {
                self.swipe_begins(event.fingers());
                let e = GestureSwipeBeginEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time(), fingers: event.fingers() };
                self.pointer.clone().gesture_swipe_begin(self, &e);
            }
            InputEvent::GestureSwipeUpdate { event } => {
                self.swipe_on(event.delta_x(), event.delta_y());
                self.pointer.clone().gesture_swipe_update(self, &GestureSwipeUpdateEvent { time: event.time(), delta: event.delta() });
            }
            InputEvent::GestureSwipeEnd { event } => {
                self.gesture_done(event.cancelled());
                let e = GestureSwipeEndEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time(), cancelled: event.cancelled() };
                self.pointer.clone().gesture_swipe_end(self, &e);
            }
            InputEvent::GesturePinchBegin { event } => {
                self.input.swipe =
                    Some(Swipe { fingers: event.fingers(), x: 0.0, y: 0.0, scale: 1.0, pinch: true, leads: None, speed: (0.0, 0.0) });
                let e = GesturePinchBeginEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time(), fingers: event.fingers() };
                self.pointer.clone().gesture_pinch_begin(self, &e);
            }
            InputEvent::GesturePinchUpdate { event } => {
                if let Some(s) = &mut self.input.swipe {
                    s.scale = event.scale();
                }
                let e =
                    GesturePinchUpdateEvent { time: event.time(), delta: event.delta(), scale: event.scale(), rotation: event.rotation() };
                self.pointer.clone().gesture_pinch_update(self, &e);
            }
            InputEvent::GesturePinchEnd { event } => {
                self.gesture_done(event.cancelled());
                let e = GesturePinchEndEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time(), cancelled: event.cancelled() };
                self.pointer.clone().gesture_pinch_end(self, &e);
            }
            InputEvent::GestureHoldBegin { event } => {
                let e = GestureHoldBeginEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time(), fingers: event.fingers() };
                self.pointer.clone().gesture_hold_begin(self, &e);
            }
            InputEvent::GestureHoldEnd { event } => {
                let e = GestureHoldEndEvent { serial: SERIAL_COUNTER.next_serial(), time: event.time(), cancelled: event.cancelled() };
                self.pointer.clone().gesture_hold_end(self, &e);
            }
            InputEvent::TouchDown { event } => {
                self.device_used(&event.device().name());
                let (Some(touch), Some(p)) = (self.seat.get_touch(), self.touch_point(&event)) else { return };
                self.press_at(p, 0x110, true);
                let under = self.surface_under(p);
                let e = DownEvent { slot: event.slot(), location: p, serial: SERIAL_COUNTER.next_serial(), time: event.time() };
                touch.down(self, under, &e);
            }
            InputEvent::TouchMotion { event } => {
                let (Some(touch), Some(p)) = (self.seat.get_touch(), self.touch_point(&event)) else { return };
                let under = self.surface_under(p);
                touch.motion(self, under, &TouchMotion { slot: event.slot(), location: p, time: event.time() });
            }
            InputEvent::TouchUp { event } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.up(self, &UpEvent { slot: event.slot(), serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                }
            }
            InputEvent::TouchFrame { .. } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.frame(self);
                }
            }
            InputEvent::TouchCancel { .. } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.cancel(self);
                }
            }
            InputEvent::SwitchToggle { event } => {
                if event.switch() == Some(Switch::Lid) {
                    self.lid(event.state() == SwitchState::On);
                }
            }
            InputEvent::TabletToolAxis { event } => {
                let own = self.own(&event.device().name()).cloned();
                if let Some(p) = self.touch_point(&event) {
                    self.point_at(p, event.time());
                    let under = self.surface_under(p);
                    if let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) {
                        use smithay::input::tablet::tool::{AxisFrame, MotionEvent};
                        let frame = AxisFrame {
                            pressure: event.pressure_has_changed().then(|| crate::devices::pressed(event.pressure(), own.as_ref())),
                            distance: event.distance_has_changed().then(|| event.distance()),
                            tilt: event.tilt_has_changed().then(|| event.tilt()),
                            rotation: event.rotation_has_changed().then(|| event.rotation()),
                            slider: event.slider_has_changed().then(|| event.slider_position()),
                            wheel: event.wheel_has_changed().then(|| (event.wheel_delta(), event.wheel_delta_discrete())),
                        };
                        tool.axis(self, frame);
                        tool.motion(self, under, &MotionEvent { location: p, serial: SERIAL_COUNTER.next_serial(), time: event.time() });
                        tool.frame(self, event.time());
                    }
                }
            }
            InputEvent::TabletToolProximity { event } => self.pen_near::<B>(&event),
            InputEvent::TabletToolTip { event } => {
                self.device_used(&event.device().name());
                let down = event.tip_state() == TabletToolTipState::Down;
                if let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) {
                    let serial = SERIAL_COUNTER.next_serial();
                    if down {
                        self.press_at(self.pointer.current_location(), 0x110, true);
                        tool.down(self, &smithay::input::tablet::tool::DownEvent { serial, time: event.time() });
                    } else {
                        tool.up(self, &smithay::input::tablet::tool::UpEvent { serial, time: event.time() });
                    }
                    tool.frame(self, event.time());
                }
            }
            InputEvent::TabletToolButton { event } => {
                // The button of a pen can become one of a mouse, or a key.
                let own = self.own(&event.device().name()).map(iterum_components::Device::changes).unwrap_or_default();
                if own.iter().any(|c| c.0 == event.button()) {
                    let down = event.button_state() == ButtonState::Pressed;
                    return self.device_pressed(&event.device().name(), event.button(), down, event.time());
                }
                if let Some(tool) = self.seat.tablet_seat().get_tool(&event.tool()) {
                    let e = smithay::input::tablet::tool::ButtonEvent {
                        button: event.button(),
                        state: event.button_state(),
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    };
                    tool.button(self, &e);
                    tool.frame(self, event.time());
                }
            }
            _ => {}
        }
    }

    fn pen_near<B: InputBackend>(&mut self, event: &B::TabletToolProximityEvent) {
        use smithay::input::tablet::tool::{AxisFrame, ProximityInEvent, ProximityOutEvent};
        let seat = self.seat.tablet_seat();
        // Put down somewhere else, it goes on from where the pointer is.
        self.input.own.pen = None;
        let Some(p) = self.touch_point(event) else { return };
        let dh = self.dh.clone();
        let Some(tablet) = seat.get_tablet(&(&event.device()).into()) else { return };
        let tool = seat.add_wp_tool(self, &dh, &event.tool());
        let serial = SERIAL_COUNTER.next_serial();
        match event.state() {
            ProximityState::In => {
                self.point_at(p, event.time());
                let under = self.surface_under(p);
                tool.proximity_in(
                    self,
                    under,
                    tablet,
                    &ProximityInEvent { location: p, serial, time: event.time(), axis: Some(AxisFrame::default()) },
                );
            }
            ProximityState::Out => tool.proximity_out(self, &ProximityOutEvent { serial, time: event.time() }),
        }
        tool.frame(self, event.time());
    }

    /// Whether the person wants the PC back. Gives true for an `Esc` that only meant this, and isn't for a window.
    fn hand_takes_over<B: InputBackend>(&mut self, event: &InputEvent<B>) -> bool {
        use smithay::backend::input::PointerMotionEvent as _;
        /// A knock against the table moves the mouse too.
        const FAR: f64 = 24.0;
        let (moved, esc) = match event {
            InputEvent::PointerMotion { event } => (event.delta_x().hypot(event.delta_y()), false),
            InputEvent::PointerMotionAbsolute { event } => {
                let at = self.pointer.current_location();
                (self.absolute(event).map_or(0.0, |p| (p.x - at.x).hypot(p.y - at.y)), false)
            }
            InputEvent::PointerButton { .. } | InputEvent::TouchDown { .. } => (FAR, false),
            InputEvent::Keyboard { event } => {
                let esc = event.key_code().raw() == 9 && event.state() == KeyState::Pressed;
                (if esc { FAR } else { 0.0 }, esc)
            }
            _ => (0.0, false),
        };
        let far = if esc { FAR } else { self.input.hand.unwrap_or(0.0) + moved };
        self.input.hand = (far < FAR).then_some(far);
        if far >= FAR {
            self.ipc.tell_hand();
        }
        esc
    }

    /// A pointer in a window, for somebody who can't hold a mouse.
    pub fn point_in(&mut self, id: u64, at: Point<f64, Logical>, what: iterum_ipc::Hit) -> Result<(), &'static str> {
        use iterum_ipc::Hit;
        use smithay::backend::input::InputTime;
        if self.lock.active {
            return Err("The PC is locked.");
        }
        let w = self.win(id).ok_or("This window isn't there any more.")?;
        if w.behind && !self.is_visible(w) {
            return self.point_behind(id, at, what);
        }
        let corner = w.rect.loc.to_f64();
        let p = corner + at;
        let mine = |s: &Self| s.win(id).and_then(|w| w.under(p)).map(|(s, _)| s);
        // What was seen there has to be what is hit. Another window or a question may have come in front.
        let same = |s: &Self| mine(s).is_some_and(|m| s.surface_under(p).is_some_and(|(u, _)| u == m));
        if !self.is_visible(w) || !same(self) {
            return Err("Something else is in front of it.");
        }
        self.point_at(p, InputTime::now());
        match what {
            Hit::Click { button, times } => {
                let button = [0x110, 0x112, 0x111][usize::from(button.clamp(1, 3)) - 1];
                for _ in 0..times.clamp(1, 3) {
                    self.pointer_button(button, ButtonState::Pressed, InputTime::now());
                    self.pointer_button(button, ButtonState::Released, InputTime::now());
                }
            }
            Hit::Drag { x, y } => {
                self.pointer_button(0x110, ButtonState::Pressed, InputTime::now());
                self.drag_on(p, corner + Point::from((x, y)), 1);
            }
            Hit::Scroll { down, across } => {
                let mut frame = AxisFrame::new(InputTime::now()).source(AxisSource::Wheel);
                for (a, v) in [(Axis::Horizontal, across.clamp(-50.0, 50.0)), (Axis::Vertical, down.clamp(-50.0, 50.0))] {
                    if v != 0.0 {
                        frame = frame.value(a, v * 15.0).v120(a, (v * 120.0) as i32);
                    }
                }
                let pointer = self.pointer.clone();
                pointer.axis(self, frame);
                pointer.frame(self);
            }
        }
        Ok(())
    }

    /// A program notices a drag only if the mouse really moves, so it goes there in small steps.
    fn drag_on(&mut self, from: Point<f64, Logical>, to: Point<f64, Logical>, step: u32) {
        use smithay::backend::input::InputTime;
        const STEPS: u32 = 12;
        let part = f64::from(step) / f64::from(STEPS);
        self.point_at((from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part).into(), InputTime::now());
        self.after(Duration::from_millis(12), move |s| {
            // The screen was locked, or the person let go with a button of their own.
            if !s.input.buttons.contains(&0x110) {
                return;
            }
            if step < STEPS && !s.lock.active {
                s.drag_on(from, to, step + 1);
            } else {
                s.pointer_button(0x110, ButtonState::Released, InputTime::now());
            }
        });
    }

    // -- keys

    pub fn virtual_key(&mut self, event: InputEvent<VirtualKeyboardBackend>) {
        let InputEvent::Keyboard { event } = event else { return };
        let Some(k) = self.seat.get_keyboard() else { return };
        self.activity();
        let device = event.device();
        // What helps with typing, such as fcitx, gets every key first and hands back those it has no use for. They go to the
        // window, or they would go round and round. Its shortcuts were looked at when the real key came.
        let helper = self.seat.input_method().keyboard_grab_client();
        if helper.is_some() && helper == device.client() {
            k.input_forward_bypassing_grab(self, event.key_code(), event.state(), SERIAL_COUNTER.next_serial(), event.time(), true);
            return;
        }
        if let Some(map) = device.keymap()
            && let Err(e) = k.set_keymap_from_keymap_file(self, map)
        {
            warn!("A program sent a keyboard layout that doesn't work: {e:?}");
        }
        self.layout_of_program();
        self.key(event.key_code(), event.state(), event.time());
    }

    /// A menu takes a moment to open. Someone who types quickly would lose the first
    /// letters to the window behind it, so they wait here until the menu is ready.
    pub fn keep_keys_for_menu(&mut self) {
        if self.panel_focus.is_none() && self.input.kept_keys.is_none() && !self.lock.active {
            self.input.kept_keys = Some(vec![]);
            // If no menu comes, nothing may be lost either. A slow PC needs a while to open one.
            self.input.keep_until = self.after(Duration::from_millis(1500), |s| {
                s.input.keep_until = None;
                s.give_kept_keys();
            });
        }
    }

    pub fn give_kept_keys(&mut self) {
        // Else it would end the waiting for the next menu too early.
        if let Some(t) = self.input.keep_until.take() {
            self.handle.remove(t);
        }
        for (code, state, time) in self.input.kept_keys.take().unwrap_or_default() {
            self.key(code, state, time);
        }
    }

    pub fn key(&mut self, code: Keycode, state: KeyState, time: smithay::backend::input::InputTime) {
        if !self.set.keyboard.sticky_keys {
            self.let_go_of_sticky(time);
            self.key_now(code, state, time);
            return;
        }
        for (c, s) in self.input.sticky.step(code, state) {
            self.key_now(c, s, time);
        }
    }

    /// For the keyboard on the screen. The keys stay down for a moment, as under a finger: programs that look at
    /// the keyboard once for each picture, such as games, would never see one that is up again at once.
    pub fn press_keys(&mut self, keys: &[u32]) {
        use smithay::backend::input::InputTime;
        // No real keyboard has other keys, and nobody types behind the lock screen.
        let keys: Vec<Keycode> = keys.iter().filter(|k| (9..=255).contains(*k)).take(6).map(|k| Keycode::new(*k)).collect();
        self.let_go_of_screen_keys();
        if self.lock.active {
            return;
        }
        // It shows the letters of everybody's layout.
        if self.input.own.layout.is_some() {
            self.take_layout(None);
        }
        for k in &keys {
            self.key_now(*k, KeyState::Pressed, InputTime::now());
        }
        self.input.screen_keys = keys;
        self.input.screen_keys_end = self.after(Duration::from_millis(35), |s| {
            s.input.screen_keys_end = None;
            s.let_go_of_screen_keys();
        });
    }

    /// In the opposite order, so that Shift is there until the letter is done.
    fn let_go_of_screen_keys(&mut self) {
        if let Some(t) = self.input.screen_keys_end.take() {
            self.handle.remove(t);
        }
        for k in std::mem::take(&mut self.input.screen_keys).into_iter().rev() {
            self.key_now(k, KeyState::Released, smithay::backend::input::InputTime::now());
        }
    }

    fn let_go_of_sticky(&mut self, time: smithay::backend::input::InputTime) {
        for (c, s) in self.input.sticky.let_go() {
            self.key_now(c, s, time);
        }
    }

    fn key_now(&mut self, code: Keycode, state: KeyState, time: smithay::backend::input::InputTime) {
        if let Some(kept) = &mut self.input.kept_keys {
            kept.push((code, state, time));
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let serial = SERIAL_COUNTER.next_serial();
        self.repeat_for_programs(&keyboard, code, state, time);
        let pressed = state == KeyState::Pressed;
        if let Some(t) = self.bind_repeat.take() {
            self.handle.remove(t);
        }
        if pressed && self.set.pointer.hide_while_typing {
            self.cursor_hidden = true;
            self.redraw_all();
        }
        let focus = keyboard.current_focus();
        let grabbed = focus.as_ref().and_then(|s| {
            use smithay::wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat;
            self.seat.keyboard_shortcuts_inhibitor_for_surface(s)
        });
        let cx = Context { locked: self.lock.active, grabbed: grabbed.is_some_and(|i| i.is_active()) };
        let cmd = self.set.keyboard.cmd_key != CmdKey::None && !cx.grabbed;

        // What a screen reader asked for goes to it alone. Its keys change nothing else, such as Caps Lock.
        let before = keyboard.modifier_state();
        let mut for_reader = false;

        let mut actions = Vec::new();
        let mut repeat = false;
        let mut wait = None;
        let mut finish = None;
        let mut translate = false;
        let mut power = false;
        keyboard.input::<(), _>(self, code, state, serial, time, |s, mods, key| {
            let sym = key.raw_latin_sym_or_raw_current_sym().unwrap_or_else(|| key.modified_sym());
            let now = key.modified_sym();
            let on = [mods.shift, mods.caps_lock, mods.ctrl, mods.alt, mods.num_lock, false, mods.logo, mods.iso_level3_shift];
            let k = crate::reader::Key {
                released: !pressed,
                state: on.iter().enumerate().map(|(i, on)| u32::from(*on) << i).sum(),
                sym: now.raw(),
                letter: now.key_char().map_or(0, u32::from),
                code: code.raw(),
            };
            if s.reader.key(k, s.lock.active) {
                for_reader = true;
                s.input.ignored.push(key.raw_code());
                return FilterResult::Intercept(());
            }
            let held: Held = [mods.logo, mods.ctrl, mods.alt, mods.shift];
            // xkb counts a modifier as held from its own press on. We want what was held besides it.
            let name = key_name(&xkb::keysym_get_name(sym), sym.key_char());
            let Some(name) = name else { return FilterResult::Forward };
            let me = iterum_schema::keys::MODIFIERS.iter().position(|m| *m == name);
            let mut before = held;
            if let (Some(m), true) = (me, pressed) {
                before[m] = false;
            }
            s.input.held = held;
            if let (Some(m), false) = (me, pressed) {
                s.input.held[m] = false;
                before[m] = true;
            }
            if pressed && s.vt_key(&key, mods) {
                return FilterResult::Intercept(());
            }
            // No setting, no program and no lock screen can take this one away: a style may have hidden everything else.
            let own_css = || s.config.sheets().iter().any(|l| l.origin == iterum_config::Origin::Css);
            if pressed && name == "Esc" && before == [true, true, false, true] && own_css() {
                actions.push(Doing::just(Action::PlainLook, ""));
                s.input.ignored.push(key.raw_code());
                return FilterResult::Intercept(());
            }
            if let Some(sw) = &s.switcher {
                // The switcher stays open while its modifiers are held.
                if !pressed && sw.held.iter().zip(s.input.held).any(|(needed, now)| *needed && !now) {
                    finish = Some(true);
                } else if pressed && name == "Esc" {
                    finish = Some(false);
                    return FilterResult::Intercept(());
                } else if pressed && matches!(name.as_str(), "Left" | "Right") {
                    actions.push(Doing::just(Action::SwitchWindows, if name == "Left" { "previous" } else { "next" }));
                    return FilterResult::Intercept(());
                }
            }
            let code = code.raw();
            let d = if pressed { s.binds.press(code, &name, before, cx) } else { s.binds.release(code, &name, before, cx) };
            actions.extend(d.run.iter().map(doing));
            (repeat, wait) = (d.repeat, d.wait_for);
            if pressed && name == "XF86PowerOff" && d.run.is_empty() {
                power = true;
                s.input.ignored.push(key.raw_code());
                return FilterResult::Intercept(());
            }
            if d.swallow {
                s.input.ignored.push(key.raw_code());
                return FilterResult::Intercept(());
            }
            if cmd && pressed && me.is_none() && before[0] && !before[1] && !before[2] {
                translate = true;
                return FilterResult::Intercept(());
            }
            FilterResult::Forward
        });
        if !pressed {
            self.input.ignored.retain(|c| *c != code);
        }
        if for_reader && keyboard.modifier_state().caps_lock != before.caps_lock {
            keyboard.set_modifier_state(before);
        }
        if translate {
            self.press_as_ctrl(code, time);
        } else if !pressed && self.input.translated.contains(&code) {
            self.input.translated.retain(|c| *c != code);
        }
        if power {
            self.power_button();
        }
        if let Some(choose) = finish {
            self.finish_switch(choose);
        }
        if let Some(wait) = wait {
            self.bind_repeat = self.after(Duration::from_millis(500), move |s| {
                if let Some(b) = s.binds.held_long(wait) {
                    s.act(&doing(&b));
                }
            });
        }
        if repeat && let Some(first) = actions.first().cloned() {
            self.repeat_action(first, Duration::from_millis(u64::from(self.set.keyboard.repeat_delay)));
        }
        for a in actions {
            self.act(&a);
        }
    }

    fn repeat_action(&mut self, d: Doing, wait: Duration) {
        self.bind_repeat = self.after(wait, move |s| {
            s.act(&d);
            let rate = u64::from(s.set.keyboard.repeat_rate.max(1));
            s.repeat_action(d, Duration::from_millis(1000 / rate));
        });
    }

    fn repeat_for_programs(
        &mut self,
        keyboard: &smithay::input::keyboard::KeyboardHandle<Self>,
        code: Keycode,
        state: KeyState,
        time: smithay::backend::input::InputTime,
    ) {
        let mut repeat = std::mem::replace(&mut self.repeat, smithay::input::keyboard::repeat::KeyRepeat::new(self.handle.clone()));
        repeat.key_event(keyboard, code, state, time, |s: &mut Self, code, time| {
            let Some(k) = s.seat.get_keyboard() else { return };
            k.input_repeat::<(), _>(s, code, SERIAL_COUNTER.next_serial(), time, |s, _, key| {
                if s.input.ignored.contains(&key.raw_code()) { FilterResult::Intercept(()) } else { FilterResult::Forward }
            });
        });
        self.repeat = repeat;
    }

    /// Cmd+C on a Mac keyboard becomes Ctrl+C, or Ctrl+Shift+C in a terminal.
    fn press_as_ctrl(&mut self, code: Keycode, time: smithay::backend::input::InputTime) {
        let Some(k) = self.seat.get_keyboard() else { return };
        let real = k.modifier_state();
        let terminal = self.active.and_then(|id| self.win(id)).is_some_and(|w| is_terminal(&w.app));
        let mods = ModifiersState { ctrl: true, logo: false, alt: false, shift: real.shift || terminal, ..real };
        k.set_modifier_state(mods);
        for state in [KeyState::Pressed, KeyState::Released] {
            k.input::<(), _>(self, code, state, SERIAL_COUNTER.next_serial(), time, |_, _, _| FilterResult::Forward);
        }
        k.set_modifier_state(real);
        k.advertise_modifier_state(self);
        self.input.translated.push(code);
    }

    /// Ctrl+Alt+F1 and so on go to a text screen, even if the desktop is stuck.
    fn vt_key(&mut self, key: &smithay::input::keyboard::KeysymHandle<'_>, _: &ModifiersState) -> bool {
        let sym = key.modified_sym().raw();
        let (first, last) = (xkb::keysyms::KEY_XF86Switch_VT_1, xkb::keysyms::KEY_XF86Switch_VT_12);
        if (first..=last).contains(&sym) {
            let vt = (sym - first + 1) as i32;
            self.handle.insert_idle(move |s| s.backend_switch_vt(vt));
            return true;
        }
        false
    }

    /// Types a text into the program in use. False if that isn't possible, and then the shell does it with the clipboard.
    ///
    /// For a moment the keyboard has a layout with just the letters of this text, and they are pressed like all other keys.
    /// So every program takes them, in every writing, and nothing that is pressed afterwards can overtake them.
    pub fn type_text(&mut self, text: &str) -> bool {
        /// More would take programs long that do something with each letter. Pasting is right for that.
        const MOST: usize = 2000;
        // A menu that asked for this may still be closing.
        if text.is_empty() || text.chars().count() > MOST || self.panel_focus.is_some() || self.lock.active {
            return false;
        }
        let input = self.seat.input_method().clone();
        if input.keyboard_grabbed() {
            // Somebody writes Korean or the like, and these keys would become other letters there.
            return self.commit_text(text);
        }
        let Some(k) = self.seat.get_keyboard() else { return false };
        let Some(keys) = crate::keys::pressed_for(text) else { return false };
        let (real, layout) = (k.modifier_state(), self.input_layout);
        for (map, codes) in keys {
            if let Err(e) = k.set_keymap_from_string(self, map) {
                warn!("A text can't be typed: {e:?}");
                self.apply_keyboard();
                return false;
            }
            k.set_modifier_state(ModifiersState { num_lock: real.num_lock, ..ModifiersState::default() });
            k.advertise_modifier_state(self);
            for c in codes {
                for state in [KeyState::Pressed, KeyState::Released] {
                    let (serial, now) = (SERIAL_COUNTER.next_serial(), smithay::backend::input::InputTime::now());
                    k.input::<(), _>(self, Keycode::new(c), state, serial, now, |_, _, _| FilterResult::Forward);
                }
            }
        }
        self.apply_keyboard();
        if layout > 0 {
            k.with_xkb_state(self, |mut cx| cx.set_layout(smithay::input::keyboard::Layout(layout as u32)));
        }
        k.set_modifier_state(real);
        k.advertise_modifier_state(self);
        true
    }

    /// Gives a text to a program as the input method does that somebody writes with.
    fn commit_text(&mut self, text: &str) -> bool {
        if text.contains(['\n', '\r', '\t']) || text.len() > 3000 {
            return false;
        }
        let (input, mut taken) = (self.seat.text_input().clone(), false);
        input.with_active_text_input(|t, _| {
            t.commit_string(Some(text.into()));
            taken = true;
        });
        if taken {
            input.done(false);
        }
        taken
    }

    pub fn send_keys(&mut self, keys: &str) {
        self.send_keys_soon(keys.to_string(), 60);
    }

    /// The keys are for the window. A menu that asked for this may still be closing.
    fn send_keys_soon(&mut self, keys: String, tries: u32) {
        if self.panel_focus.is_some() && tries > 0 {
            self.after(Duration::from_millis(25), move |s| s.send_keys_soon(keys, tries - 1));
        } else {
            self.send_keys_now(&keys);
        }
    }

    /// The key that makes this name in the current layout.
    pub fn code_of(&mut self, k: &smithay::input::keyboard::KeyboardHandle<Self>, name: &str) -> Option<Keycode> {
        k.with_xkb_state(self, |cx| {
            let xkb_lock = cx.xkb().lock().expect("not poisoned");
            // SAFETY: the keymap is only read here, while the lock is held.
            #[allow(unsafe_code)]
            let map = unsafe { xkb_lock.keymap() };
            (map.min_keycode().raw()..=map.max_keycode().raw()).map(Keycode::new).find(|c| {
                let syms = map.key_get_syms_by_level(*c, 0, 0);
                syms.iter().any(|s| key_name(&xkb::keysym_get_name(*s), s.key_char()).as_deref() == Some(name))
            })
        })
    }

    fn send_keys_now(&mut self, keys: &str) {
        let Ok(combo) = iterum_schema::keys::parse(keys) else {
            warn!("\"{keys}\" isn't a key combination");
            return;
        };
        let Some(k) = self.seat.get_keyboard() else { return };
        let code = self.code_of(&k, &combo.key);
        let Some(code) = code else { return };
        let real = k.modifier_state();
        let [logo, ctrl, alt, shift] = combo.modifiers;
        k.set_modifier_state(ModifiersState { logo, ctrl, alt, shift, ..real });
        // `input` only reports modifiers that change while it runs, and these changed before.
        k.advertise_modifier_state(self);
        for state in [KeyState::Pressed, KeyState::Released] {
            k.input::<(), _>(self, code, state, SERIAL_COUNTER.next_serial(), smithay::backend::input::InputTime::now(), |_, _, _| {
                FilterResult::Forward
            });
        }
        k.set_modifier_state(real);
        k.advertise_modifier_state(self);
    }

    pub fn apply_keyboard(&mut self) {
        let mut set = self.set.keyboard.clone();
        if let Some(own) = self.input.own.layout.as_ref().and_then(|d| self.own(d)) {
            set.layout = own.layout.clone().unwrap_or(set.layout);
            set.variant = own.variant.clone().unwrap_or_default();
            set.options = own.options.clone().unwrap_or(set.options);
        }
        let Some(k) = self.seat.get_keyboard() else { return };
        let mut options = set.options.clone();
        if set.cmd_key == CmdKey::Alt {
            // The key next to the space bar becomes Super, and Super becomes Alt.
            let swap = "altwin:swap_alt_win";
            options = if options.is_empty() { swap.into() } else { format!("{options},{swap}") };
        }
        let config = XkbConfig {
            layout: &set.layout,
            variant: &set.variant,
            options: (!options.is_empty()).then_some(options),
            ..XkbConfig::default()
        };
        if let Err(e) = k.set_xkb_config(self, config) {
            warn!("The keyboard layout \"{}\" doesn't exist: {e:?}", set.layout);
        }
        k.change_repeat_info(set.repeat_rate as i32, set.repeat_delay as i32);
        if set.num_lock {
            let mut m = k.modifier_state();
            m.num_lock = true;
            let leds = k.set_modifier_state(m);
            let _ = leds;
            self.input.set_leds(k.led_state());
        }
        self.dirty = true;
    }

    pub fn layouts(&self) -> (Vec<String>, usize) {
        let list = self.set.keyboard.layout.split(',').map(|l| l.trim().to_string()).collect();
        (list, self.input_layout)
    }

    pub fn next_layout(&mut self, to: &str) {
        let Some(k) = self.seat.get_keyboard() else { return };
        k.with_xkb_state(self, |mut cx| match to {
            "previous" => cx.cycle_prev_layout(),
            _ => match to.parse::<u32>() {
                Ok(n) if n > 0 => cx.set_layout(smithay::input::keyboard::Layout(n - 1)),
                _ => cx.cycle_next_layout(),
            },
        });
        let now = k.with_xkb_state(self, |cx| cx.xkb().lock().expect("not poisoned").active_layout().0);
        self.input_layout = now as usize;
        self.dirty = true;
    }

    // -- pointer

    /// What the pointer is on: the program's picture, or nothing when it's on a frame.
    pub fn surface_under(&self, p: Point<f64, Logical>) -> Under {
        let s = self.screen_at(p)?;
        let local = p - s.rect.loc.to_f64();
        if self.lock.active {
            let l = self.lock.surfaces.get(&s.name)?;
            return smithay::desktop::utils::under_from_surface_tree(l.wl_surface(), local, (0, 0), WindowSurfaceType::ALL)
                .map(|(surface, at)| (surface, (at + s.rect.loc).to_f64()));
        }
        let map = layer_map_for_output(&s.output);
        let on_layer = |layer: Layer| {
            map.layers_on(layer).rev().find_map(|l| {
                let at = map.layer_geometry(l)?.loc;
                l.surface_under(local - at.to_f64(), WindowSurfaceType::ALL).map(|(surface, o)| (surface, (o + at + s.rect.loc).to_f64()))
            })
        };
        if let Some(hit) = on_layer(Layer::Overlay) {
            return Some(hit);
        }
        let full = self.fullscreen_on(&s.name).is_some();
        if !full && let Some(hit) = on_layer(Layer::Top) {
            return Some(hit);
        }
        for w in self.windows.iter().rev().filter(|w| w.screen == s.name && self.is_visible(w)) {
            if w.style.over > 0 && matches!(self.part_of(w, p), Some(Part::Button(_))) {
                return None;
            }
            if let Some(hit) = w.under(p) {
                return Some(hit);
            }
            if self.part_of(w, p).is_some() {
                return None;
            }
        }
        on_layer(Layer::Bottom).or_else(|| on_layer(Layer::Background))
    }

    /// The window that covers this whole screen, panels included.
    pub fn fullscreen_on(&self, screen: &str) -> Option<&Win> {
        let top = self.windows.iter().rev().find(|w| w.screen == screen && self.is_visible(w) && !w.on_top)?;
        top.fullscreen.then_some(top)
    }

    /// The part of a window's frame at a point.
    fn part_of(&self, w: &Win, p: Point<f64, Logical>) -> Option<Part> {
        if w.fullscreen {
            return None;
        }
        let tab = self.tab_height();
        let o = w.outer(tab);
        let set = &self.set.windows;
        let can_resize = set.resize_on_border && !w.own_title && w.place != Place::Maximized;
        let reach = if can_resize { set.resize_area as i32 } else { 0 };
        let grown = rect(o.loc.x - reach, o.loc.y - reach, o.size.w + 2 * reach, o.size.h + 2 * reach);
        if !grown.to_f64().contains(p) {
            return None;
        }
        let b = f64::from(w.style.border.max(2));
        if can_resize {
            let (x, y) = (p.x - f64::from(o.loc.x), p.y - f64::from(o.loc.y));
            let (width, height) = (f64::from(o.size.w), f64::from(o.size.h));
            let mut e = Edges { left: x < b, right: x >= width - b, top: y < b, bottom: y >= height - b };
            if e != Edges::default() {
                // Near a corner both edges move.
                let c = 16.0;
                if e.top || e.bottom {
                    (e.left, e.right) = (x < c, x >= width - c);
                }
                if e.left || e.right {
                    (e.top, e.bottom) = (e.top || y < c, e.bottom || y >= height - c);
                }
                return Some(Part::Edge(e));
            }
        }
        if !o.to_f64().contains(p) {
            return None;
        }
        if let Some((id, _)) = self.tab_places(w).into_iter().find(|(_, r)| r.to_f64().contains(p)) {
            return Some(Part::Tab(id));
        }
        let bar = title_bar(w);
        if bar.to_f64().contains(p) {
            let hit = title_buttons(self.set.title_of(&w.app), bar).into_iter().find(|(_, r)| r.to_f64().contains(p));
            // On a program's own row only the buttons are ours.
            return hit.map(|(b, _)| Part::Button(b)).or((w.style.over == 0).then_some(Part::Title));
        }
        None
    }

    /// Each tab of a window's frame and where it is.
    pub fn tab_places(&self, w: &Win) -> Vec<(u64, Rect)> {
        let Some(t) = w.tabs.and_then(|t| self.tab_sets.get(&t)).filter(|t| !w.fullscreen && !t.swallowed) else { return vec![] };
        let n = t.members.len() as i32;
        let y = w.rect.loc.y - w.head(self.tab_height());
        let gap = self.set.tabs.gap as i32;
        // With the gap after the last one, too, so that all are equally wide.
        let at = |i: i32| w.rect.loc.x + (w.rect.size.w + gap) * i / n;
        let height = self.set.tabs.height as i32;
        t.members
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, rect(at(i as i32), y, (at(i as i32 + 1) - at(i as i32) - gap).max(1), height)))
            .collect()
    }

    pub fn frame_under(&self, p: Point<f64, Logical>) -> Option<(u64, Part)> {
        let s = self.screen_at(p)?;
        if self.lock.active || self.surface_under(p).is_some() {
            return None;
        }
        self.windows
            .iter()
            .rev()
            .filter(|w| w.screen == s.name && self.is_visible(w))
            .find_map(|w| self.part_of(w, p).map(|part| (w.id, part)))
    }

    fn absolute<B: InputBackend, E: AbsolutePositionEvent<B>>(&self, event: &E) -> Option<Point<f64, Logical>> {
        // Virtual machines and remote desktops point at all screens together.
        let all = self.screens.iter().map(|s| s.rect).reduce(|a, b| a.merge(b))?;
        // A window of another desktop shows only one of them.
        let window =
            matches!(self.backend, crate::backend::Backend::Window(_)).then(|| self.screen(crate::backend::window::NAME)).flatten();
        let all = window.map_or(all, |s| s.rect);
        Some(event.position_transformed(all.size) + all.loc.to_f64())
    }

    fn touch_point<B: InputBackend, E: AbsolutePositionEvent<B>>(&mut self, event: &E) -> Option<Point<f64, Logical>> {
        let device = event.device().name();
        let own = self.own(&device).cloned();
        let s = self.screen_for(&device)?;
        let t = s.output.current_transform();
        let size = t.invert().transform_size(s.rect.size);
        let p = event.position_transformed(size);
        let (w, h) = (f64::from(size.w.max(1)), f64::from(size.h.max(1)));
        let (x, y) = crate::devices::placed((p.x / w, p.y / h), own.as_ref());
        if own.is_some_and(|o| o.like_mouse == Some(true)) {
            // The way over the whole tablet is the way over the whole screen.
            let (w, h) = (f64::from(s.rect.size.w), f64::from(s.rect.size.h));
            let old = self.input.own.pen.replace((x, y)).unwrap_or((x, y));
            let at = self.pointer.current_location();
            let to = at + Point::from(((x - old.0) * w, (y - old.1) * h));
            return Some(self.clamp(at, to));
        }
        Some(t.transform_point_in(Point::from((x * w, y * h)), &size.to_f64()) + s.rect.loc.to_f64())
    }

    fn clamp(&self, from: Point<f64, Logical>, to: Point<f64, Logical>) -> Point<f64, Logical> {
        if self.screen_at(to).is_some() {
            return to;
        }
        let Some(r) = self.screen_at(from).or(self.screens.first()).map(|s| s.rect.to_f64()) else { return to };
        let end = |start: f64, size: f64| start + size - 0.5;
        (to.x.clamp(r.loc.x, end(r.loc.x, r.size.w)), to.y.clamp(r.loc.y, end(r.loc.y, r.size.h))).into()
    }

    fn pointer_moved<B: InputBackend>(&mut self, event: &B::PointerMotionEvent) {
        let pointer = self.pointer.clone();
        let at = pointer.current_location();
        let under = self.surface_under(at);
        let (mut locked, mut region) = (false, None);
        if let Some((surface, origin)) = &under {
            with_pointer_constraint(surface, &pointer, |c| {
                let Some(c) = c.filter(|c| c.is_active()) else { return };
                if !c.region().is_none_or(|r| r.contains((at - *origin).to_i32_floor())) {
                    return;
                }
                match &*c {
                    PointerConstraint::Locked(_) => locked = true,
                    PointerConstraint::Confined(c) => region = Some(c.region().cloned()),
                }
            });
        }
        let e = RelativeMotionEvent { delta: event.delta(), delta_unaccel: event.delta_unaccel(), time: event.time() };
        pointer.relative_motion(self, under.clone(), &e);
        if locked {
            pointer.frame(self);
            return;
        }
        let (mut by, pad) = (event.delta(), &self.set.touchpad);
        if (pad.flip_x || pad.flip_y) && event.device().has_capability(smithay::backend::input::DeviceCapability::Gesture) {
            by = (if pad.flip_x { -by.x } else { by.x }, if pad.flip_y { -by.y } else { by.y }).into();
        }
        let to = self.clamp(at, at + by);
        if let Some(region) = region {
            // Kept inside the window, as games in a window ask for.
            let inside = under.as_ref().is_some_and(|(s, origin)| {
                region.is_none_or(|r| r.contains((to - *origin).to_i32_floor())) && self.surface_under(to).is_some_and(|(n, _)| n == *s)
            });
            if !inside {
                pointer.frame(self);
                return;
            }
        }
        self.point_at(to, event.time());
        let after = self.surface_under(to);
        if let Some((surface, origin)) = after {
            with_pointer_constraint(&surface, &pointer, |c| {
                if let Some(c) = c.filter(|c| !c.is_active())
                    && c.region().is_none_or(|r| r.contains((to - origin).to_i32_floor()))
                {
                    c.activate();
                }
            });
        }
    }

    pub fn point_at(&mut self, p: Point<f64, Logical>, time: smithay::backend::input::InputTime) {
        let pointer = self.pointer.clone();
        // A menu that was closed with a key would swallow this movement. The next click would then
        // land where the pointer was before.
        if self.popup_grab.as_ref().is_some_and(smithay::desktop::PopupGrab::has_ended) {
            self.popup_grab = None;
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        }
        let p = self.clamp(pointer.current_location(), p);
        self.cursor_hidden = false;
        self.cursor_moved = self.now();
        self.watch_pointer();
        let under = self.surface_under(p);
        let frame = if pointer.is_grabbed() { None } else { self.frame_under(p) };
        if self.input.hover != frame {
            self.input.hover = frame;
            self.redraw_all();
        }
        if !pointer.is_grabbed() {
            self.own_cursor = match frame {
                Some((_, Part::Edge(e))) => Some(e.cursor()),
                Some(_) => Some(CursorIcon::Default),
                None => None,
            };
        }
        self.input.under.clone_from(&under);
        pointer.motion(self, under, &MotionEvent { location: p, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
        if self.set.windows.focus == FocusMouse::Hover && self.input.buttons.is_empty() && !pointer.is_grabbed() && !self.lock.active {
            let id = frame
                .map(|(id, _)| id)
                .or_else(|| self.windows.iter().rev().find(|w| self.is_visible(w) && w.under(p).is_some()).map(|w| w.id));
            let far = f64::from(self.set.windows.focus_distance);
            let moved = self.input.focus_from.is_none_or(|f| (p.x - f.x).hypot(p.y - f.y) >= far);
            if id == self.active || self.input.focus_from.is_none() {
                self.input.focus_from = Some(p);
            }
            if let Some(id) = id.filter(|id| moved && Some(*id) != self.active && self.panel_focus.is_none()) {
                self.input.focus_from = Some(p);
                let raise = std::mem::replace(&mut self.set.windows.raise_on_focus, false);
                self.focus(id);
                self.set.windows.raise_on_focus = raise;
            }
        }
        self.touch_corner(p);
        self.redraw_pointer();
    }

    /// Hides the pointer when it rests for as long as the user wants.
    pub fn watch_pointer(&mut self) {
        let wait = Duration::from_secs(self.set.pointer.hide_after.into());
        if wait.is_zero() || self.cursor_watched {
            return;
        }
        self.cursor_watched = true;
        let left = wait.saturating_sub(self.now().saturating_sub(self.cursor_moved)).max(Duration::from_millis(50));
        self.after(left, |s| {
            s.cursor_watched = false;
            let wait = Duration::from_secs(s.set.pointer.hide_after.into());
            if wait.is_zero() || s.cursor_hidden {
                return;
            }
            if s.now().saturating_sub(s.cursor_moved) >= wait && s.input.buttons.is_empty() {
                s.cursor_hidden = true;
                s.redraw_all();
            } else {
                s.watch_pointer();
            }
        });
    }

    /// A window may open, close or move under a pointer that rests. Without this, the first click there would be lost. Only
    /// when something is done with the mouse: a window that comes under it by itself isn't pointed at, and nothing in it
    /// shall light up or show a preview.
    fn look_before_use(&mut self) {
        if !self.pointer.is_grabbed()
            && self.input.buttons.is_empty()
            && self.surface_under(self.pointer.current_location()) != self.input.under
        {
            self.point_again();
        }
    }

    /// Looks again at what is under the pointer after windows moved.
    pub fn point_again(&mut self) {
        let p = self.pointer.current_location();
        let under = self.surface_under(p);
        self.input.under.clone_from(&under);
        self.pointer.clone().motion(
            self,
            under,
            &MotionEvent { location: p, serial: SERIAL_COUNTER.next_serial(), time: smithay::backend::input::InputTime::now() },
        );
        self.pointer.clone().frame(self);
    }

    pub fn warp(&mut self, p: Point<f64, Logical>) {
        self.cursor_hidden = false;
        self.cursor_moved = self.now();
        self.watch_pointer();
        self.pointer.set_location(p);
        self.point_again();
        self.redraw_all();
    }

    pub fn pull_pointer_in(&mut self) {
        let p = self.pointer.current_location();
        if self.screen_at(p).is_none()
            && let Some(r) = self.screens.first().map(|s| s.rect)
        {
            self.pointer.set_location((r.loc + r.size.downscale(2)).to_f64());
        }
    }

    fn touch_corner(&mut self, p: Point<f64, Logical>) {
        let Some(r) = self.screen_at(p).map(|s| s.rect.to_f64()) else { return };
        let (x, y) = (p.x - r.loc.x, p.y - r.loc.y);
        let (left, right, top, bottom) = (x < 2.0, x > r.size.w - 2.0, y < 2.0, y > r.size.h - 2.0);
        let corner = match (left, right, top, bottom) {
            (true, _, true, _) => Some(0),
            (_, true, true, _) => Some(1),
            (true, _, _, true) => Some(2),
            (_, true, _, true) => Some(3),
            _ => None,
        };
        let Some(c) = corner else {
            self.input.corner = None;
            return;
        };
        if self.input.corner.is_some_and(|(i, ..)| i == c) || !self.input.buttons.is_empty() {
            return;
        }
        let since = self.now();
        self.input.corner = Some((c, since, false));
        let set = &self.set.corners;
        let action = [set.top_left, set.top_right, set.bottom_left, set.bottom_right][c];
        if action == Action::None || self.lock.active {
            return;
        }
        self.after(Duration::from_millis(u64::from(set.delay)), move |s| {
            if s.input.corner == Some((c, since, false)) {
                s.input.corner = Some((c, since, true));
                s.act(&Doing::just(action, ""));
            }
        });
    }

    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: smithay::backend::input::InputTime) {
        let down = state == ButtonState::Pressed;
        self.binds.disturb();
        if down {
            self.look_before_use();
            if button == 0x110 {
                self.pressed_at(self.pointer.current_location());
            }
            self.input.buttons.push(button);
            let name = match button {
                0x110 => "MouseLeft",
                0x111 => "MouseRight",
                0x112 => "MouseMiddle",
                0x113 | 0x116 => "MouseBack",
                0x114 | 0x115 => "MouseForward",
                _ => "",
            };
            let cx = Context { locked: self.lock.active, grabbed: false };
            let d = self.binds.press(button, name, self.input.held, cx);
            if d.swallow {
                let id = self.window_at(self.pointer.current_location());
                for b in &d.run {
                    self.act(&Doing { window: id, ..doing(b) });
                }
                return;
            }
            if self.press_at(self.pointer.current_location(), button, false) {
                return;
            }
        } else {
            self.input.buttons.retain(|b| *b != button);
            let used = self.binds.release(button, "", [false; 4], Context::default()).swallow;
            if self.release_frame(button) {
                return;
            }
            if used && !self.pointer.is_grabbed() {
                return;
            }
        }
        let e = ButtonEvent { button, state, serial: SERIAL_COUNTER.next_serial(), time };
        let pointer = self.pointer.clone();
        pointer.button(self, &e);
        pointer.frame(self);
        if !down {
            // Ctrl and a click also belong together.
            self.let_go_of_sticky(time);
            self.point_again();
        }
    }

    pub fn window_at(&self, p: Point<f64, Logical>) -> Option<u64> {
        let name = self.screen_at(p)?.name.clone();
        let tab = self.tab_height();
        self.windows
            .iter()
            .rev()
            .find(|w| w.screen == name && self.is_visible(w) && (w.outer(tab).to_f64().contains(p) || w.under(p).is_some()))
            .map(|w| w.id)
    }

    /// Where a menu opens: "240,120", counted from the corner of the screen.
    fn place_on_screen(&self, p: Point<f64, Logical>) -> String {
        let corner = self.screen_at(p).map_or((0, 0).into(), |s| s.rect.loc);
        let p = p.to_i32_round::<i32>() - corner;
        format!("{},{}", p.x, p.y)
    }

    /// Focus and frame clicks. True when the click was for a frame.
    fn press_at(&mut self, p: Point<f64, Logical>, button: u32, touch: bool) -> bool {
        if self.lock.active || self.pointer.is_grabbed() {
            return false;
        }
        if let Some((id, part)) = self.frame_under(p) {
            self.focus(id);
            self.press_frame(id, part, button, touch);
            return true;
        }
        let on_popup = |s: &WlSurface| self.popups.find_popup(s).is_some();
        let Some((surface, _)) = self.surface_under(p) else {
            self.panel_focus = None;
            self.update_focus();
            // The empty desktop has a menu, as everywhere else.
            if button == 0x111 && !touch {
                self.act(&Doing::just(Action::DesktopMenu, &self.place_on_screen(p)));
                return true;
            }
            return false;
        };
        if on_popup(&surface) {
            return false;
        }
        if let Some(id) =
            self.windows.iter().rev().find(|w| self.is_visible(w) && w.under(p).is_some_and(|(s, _)| s == surface)).map(|w| w.id)
        {
            self.panel_focus = None;
            let only_focus = !self.set.windows.click_counts && self.active != Some(id) && !touch;
            self.focus(id);
            // Its release isn't for the window either.
            return only_focus;
        }
        // A panel. It gets the keyboard only if it asked for it.
        let wants = self.screens.iter().find_map(|s| {
            let map = layer_map_for_output(&s.output);
            let l = map.layer_for_surface(&surface, WindowSurfaceType::ALL)?;
            Some((l.wl_surface().clone(), l.cached_state().keyboard_interactivity))
        });
        self.panel_focus = wants.filter(|(_, k)| *k != KeyboardInteractivity::None).map(|(s, _)| s);
        self.update_focus();
        false
    }

    fn press_frame(&mut self, id: u64, part: Part, button: u32, touch: bool) {
        let left = button == 0x110;
        match part {
            Part::Edge(e) if left => self.start_resize(id, e),
            Part::Button(b) if left => {
                self.input.pressed = Some((id, b));
                self.redraw_all();
                if touch {
                    self.release_frame(button);
                }
            }
            Part::Tab(t) if left => {
                self.focus(t);
            }
            Part::Tab(t) if button == 0x112 && self.set.tabs.middle_click_close => {
                if let Some(w) = self.win(t) {
                    w.toplevel().send_close();
                }
            }
            Part::Title if left => {
                let now = self.now();
                let double = self.input.last_click.is_some_and(|(t, i)| i == id && now.saturating_sub(t) < Duration::from_millis(400));
                self.input.last_click = (!double).then_some((now, id));
                if double {
                    match self.set.title.double_click {
                        TitleClick::Maximize => self.toggle_maximize(id),
                        TitleClick::Minimize => self.minimize(id),
                        TitleClick::None => {}
                    }
                } else if !touch {
                    self.start_move(id, false);
                }
            }
            _ if button == 0x111 => {
                let at = self.place_on_screen(self.pointer.current_location());
                self.act(&Doing { window: Some(id), ..Doing::just(Action::WindowMenu, &at) });
            }
            _ => {}
        }
    }

    /// A button only acts when it is let go on the same button, so a slip can be taken back.
    fn release_frame(&mut self, button: u32) -> bool {
        if button != 0x110 {
            return self.frame_under(self.pointer.current_location()).is_some() && !self.pointer.is_grabbed();
        }
        let Some((id, b)) = self.input.pressed.take() else { return false };
        self.redraw_all();
        if self.frame_under(self.pointer.current_location()) == Some((id, Part::Button(b))) {
            match b {
                WindowButton::Close => {
                    if let Some(w) = self.win(id) {
                        w.toplevel().send_close();
                    }
                }
                WindowButton::Minimize => self.minimize(id),
                WindowButton::Maximize => self.toggle_maximize(id),
            }
        }
        true
    }

    fn scroll<B: InputBackend>(&mut self, event: &B::PointerAxisEvent) {
        self.look_before_use();
        let wheel = matches!(event.source(), AxisSource::Wheel | AxisSource::WheelTilt);
        let own = self.pointer.current_focus().and_then(|s| self.window_of_any(&s)).and_then(|w| w.rule.scroll_speed);
        let device = self.own(&event.device().name()).and_then(|o| o.scroll_speed);
        let speed = own.unwrap_or(1.0) * device.unwrap_or(if wheel { self.set.mouse.scroll_speed } else { self.set.touchpad.scroll_speed });
        let amount = |a: Axis| event.amount(a).unwrap_or_else(|| event.amount_v120(a).unwrap_or(0.0) * 15.0 / 120.0);
        let (x, y) = (amount(Axis::Horizontal), amount(Axis::Vertical));
        if wheel {
            // A shortcut counts whole steps of the wheel.
            let steps = |a: Axis| event.amount_v120(a).unwrap_or(0.0) / 120.0;
            self.input.wheel.0 += steps(Axis::Horizontal);
            self.input.wheel.1 += steps(Axis::Vertical);
            let mut swallow = false;
            for (n, back, forward) in [(self.input.wheel.0, "WheelLeft", "WheelRight"), (self.input.wheel.1, "WheelUp", "WheelDown")] {
                let name = if n > 0.0 { forward } else { back };
                let cx = Context { locked: self.lock.active, grabbed: false };
                if n == 0.0 {
                    continue;
                }
                let d = self.binds.press(0xFFFF, name, self.input.held, cx);
                self.binds.release(0xFFFF, name, self.input.held, cx);
                swallow |= d.swallow;
                if n.abs() >= 1.0 {
                    for b in &d.run {
                        self.act(&doing(b));
                    }
                }
            }
            self.input.wheel = (self.input.wheel.0 % 1.0, self.input.wheel.1 % 1.0);
            if swallow {
                return;
            }
        }
        let mut frame = AxisFrame::new(event.time()).source(event.source());
        for (a, v) in [(Axis::Horizontal, x), (Axis::Vertical, y)] {
            if v != 0.0 {
                frame = frame.relative_direction(a, event.relative_direction(a)).value(a, v * speed);
                if let Some(d) = event.amount_v120(a) {
                    frame = frame.v120(a, (d * speed) as i32);
                }
            }
            if event.source() == AxisSource::Finger && event.amount(a) == Some(0.0) {
                frame = frame.stop(a);
            }
        }
        let pointer = self.pointer.clone();
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    fn window_of_any(&self, surface: &WlSurface) -> Option<&Win> {
        let mut root = surface.clone();
        while let Some(p) = smithay::wayland::compositor::get_parent(&root) {
            root = p;
        }
        self.win_of(&root)
    }

    pub fn swipe_begins(&mut self, fingers: u32) {
        self.input.swipe = Some(Swipe { fingers, x: 0.0, y: 0.0, scale: 1.0, pinch: false, leads: None, speed: (0.0, 0.0) });
    }

    /// The fingers moved on. If this swipe leads to another desktop, both are seen now, and the edge between them stays
    /// under the fingers.
    pub fn swipe_on(&mut self, x: f64, y: f64) {
        let Some(s) = &mut self.input.swipe else { return };
        (s.x, s.y) = (s.x + x, s.y + y);
        s.speed = (s.speed.0 * 0.5 + x * 0.5, s.speed.1 * 0.5 + y * 0.5);
        let s = *s;
        let begins = f64::from(self.set.touchpad.swipe_begins);
        if s.leads.is_none() {
            let upright = s.y.abs() > s.x.abs();
            let follows = self.set.touchpad.follow_fingers && !self.lock.active && !self.no_movement() && self.spread.is_none();
            if !follows || s.x.abs().max(s.y.abs()) < begins || self.swiped_to(s, upright).is_none() {
                return;
            }
            if let Some(s) = &mut self.input.swipe {
                s.leads = Some(upright);
            }
        }
        let upright = s.leads.unwrap_or(s.y.abs() > s.x.abs());
        let along = if upright { s.y } else { s.x };
        let now = self.current_desktop();
        let to = self.swiped_to(s, upright).flatten();
        let p = crate::anim::pulled(along, self.swipe_length(), to.is_some());
        let way = if along < 0.0 { 1 } else { -1 };
        let style = if upright { AnimationStyle::SlideVertical } else { AnimationStyle::SlideHorizontal };
        for s in self.screens.iter_mut().filter(|s| s.desktop == now) {
            // Seen from the desktop that is still the one in use: the other one goes, as far as it isn't there yet.
            s.slide = Some(Slide { other: to.unwrap_or(0), way: -way, style, from: 1.0 - p, tween: None });
        }
        self.redraw_all();
    }

    /// How far fingers go for a whole desktop.
    fn swipe_length(&self) -> f64 {
        f64::from(self.set.touchpad.swipe_distance) * 2.5
    }

    fn gesture_for(&self, motion: Motion, fingers: u32) -> Option<&iterum_components::Gesture> {
        let held = self.input.held;
        self.set.gestures.gestures.iter().find(|g| {
            let keys = iterum_schema::keys::parse(&g.keys).map_or([false; 4], |c| c.modifiers);
            g.motion == motion && g.fingers == fingers && keys == held
        })
    }

    /// The desktop that a swipe leads to. Nothing if it does something else, and `Some(None)` if there is none on that side.
    fn swiped_to(&self, s: Swipe, upright: bool) -> Option<Option<u32>> {
        let motion = match (upright, if upright { s.y } else { s.x } < 0.0) {
            (false, true) => Motion::SwipeLeft,
            (false, false) => Motion::SwipeRight,
            (true, true) => Motion::SwipeUp,
            (true, false) => Motion::SwipeDown,
        };
        let g = self.gesture_for(motion, s.fingers).filter(|g| g.action == Action::Desktop)?;
        let now = self.current_desktop();
        // Further than the last one only where new ones are made by themselves.
        let to = self.find_desktop(&g.to).filter(|n| *n != now);
        Some(to.filter(|n| *n <= self.desktop_count || self.set.desktops.automatic))
    }

    /// The fingers were lifted. The desktop goes on to the other one, or back.
    fn swipe_ends(&mut self, s: Swipe, upright: bool, cancelled: bool) {
        let (along, speed) = if upright { (s.y, s.speed.1) } else { (s.x, s.speed.0) };
        let p = crate::anim::pulled(along, self.swipe_length(), true);
        let set = &self.set.touchpad;
        let flick = set.swipe_speed > 0 && speed.abs() >= f64::from(set.swipe_speed) && (speed < 0.0) == (along < 0.0);
        let enough = p >= set.swipe_share || flick;
        let now = self.now();
        match self.swiped_to(s, upright).flatten().filter(|_| !cancelled && enough) {
            Some(n) => {
                let screen = self.active_screen_name();
                self.screens.iter_mut().for_each(|s| s.slide = None);
                self.go_to_desktop(n, &screen);
                let style = if upright { AnimationStyle::SlideVertical } else { AnimationStyle::SlideHorizontal };
                let way = if along < 0.0 { 1 } else { -1 };
                for s in self.screens.iter_mut().filter_map(|s| s.slide.as_mut()) {
                    (s.from, s.style, s.way) = (p, style, way);
                }
            }
            None => {
                let back = crate::anim::play(Moment::Desktop, &self.set.animations, self.no_movement()).map(|p| Tween::new(now, p));
                for s in &mut self.screens {
                    s.slide = s.slide.filter(|_| back.is_some()).map(|s| Slide { tween: back, ..s });
                }
            }
        }
        self.redraw_all();
    }

    pub fn gesture_done(&mut self, cancelled: bool) {
        let Some(s) = self.input.swipe.take() else { return };
        if let Some(upright) = s.leads {
            return self.swipe_ends(s, upright, cancelled || self.lock.active);
        }
        if cancelled || self.lock.active {
            return;
        }
        let far = f64::from(self.set.touchpad.swipe_distance);
        let motion = if s.pinch {
            match s.scale {
                x if x < 0.8 => Motion::PinchIn,
                x if x > 1.25 => Motion::PinchOut,
                _ => return,
            }
        } else if s.x.abs().max(s.y.abs()) < far {
            return;
        } else if s.x.abs() > s.y.abs() {
            if s.x < 0.0 { Motion::SwipeLeft } else { Motion::SwipeRight }
        } else if s.y < 0.0 {
            Motion::SwipeUp
        } else {
            Motion::SwipeDown
        };
        if let Some(g) = self.gesture_for(motion, s.fingers) {
            let d = Doing {
                action: g.action,
                to: g.to.clone(),
                app: g.app.clone(),
                run: g.run.clone(),
                amount: g.amount,
                window: None,
                then: vec![],
            };
            self.act(&d);
        }
    }

    fn lid(&mut self, closed: bool) {
        self.happened(if closed { Happening::LidClose } else { Happening::LidOpen }, None);
        if !closed {
            return;
        }
        // With another screen connected the laptop keeps working with its lid closed.
        if self.screens.iter().any(|s| !s.name.starts_with("eDP")) {
            return;
        }
        self.do_power(self.set.power.lid);
    }

    // -- devices

    pub fn device_added(&mut self, mut device: libinput::Device) {
        use libinput::DeviceCapability as C;
        info!("Input device: {}", device.name());
        if device.has_capability(C::Touch) && self.seat.get_touch().is_none() {
            self.seat.add_touch();
        }
        if device.has_capability(C::TabletTool) {
            self.seat.tablet_seat().add_wp_tablet(&self.dh, &(&device).into());
        }
        if device.has_capability(C::Keyboard) {
            device.led_update(self.input.leds.into());
        }
        self.configure(&mut device);
        self.input.devices.push(device);
        self.apply_devices();
    }

    pub fn device_removed(&mut self, device: &libinput::Device) {
        self.input.devices.retain(|d| d != device);
        self.apply_devices();
    }

    pub fn apply_devices(&mut self) {
        let mut all = std::mem::take(&mut self.input.devices);
        for d in &mut all {
            self.configure(d);
        }
        self.input.devices = all;
    }

    fn configure(&self, d: &mut libinput::Device) {
        use iterum_components::{ScrollButton, TapButtons};
        use libinput::{
            AccelProfile, ClickMethod as Click, DeviceCapability as C, DragLockState, ScrollButtonLockState, ScrollMethod as Scroll,
            SendEventsMode, TapButtonMap,
        };
        let own = self.set.devices.devices.iter().find(|x| crate::rules::matches(&x.name, &d.name())).cloned().unwrap_or_default();
        let pad = d.config_tap_finger_count() > 0;
        let is_mouse = |d: &libinput::Device| d.has_capability(C::Pointer) && d.config_tap_finger_count() == 0;
        // Each of these fails when the device can't do it, which is fine.
        if d.has_capability(C::Pointer) {
            let (m, t) = (&self.set.mouse, &self.set.touchpad);
            let speed = own.speed.unwrap_or(if pad { t.speed } else { m.speed });
            let natural = own.natural_scroll.unwrap_or(if pad { t.natural_scroll } else { m.natural_scroll });
            let profile = own.acceleration.unwrap_or(if pad { t.acceleration } else { m.acceleration });
            let _ = d.config_accel_set_profile(if profile == Acceleration::Flat { AccelProfile::Flat } else { AccelProfile::Adaptive });
            let _ = d.config_accel_set_speed(speed);
            let _ = d.config_scroll_set_natural_scroll_enabled(natural);
            let _ = d.config_left_handed_set(own.left_handed.unwrap_or(m.left_handed));
            if !pad {
                let _ = d.config_rotation_set_angle(m.rotation);
                // The stick of a notebook comes with this method, and keeps it while the user doesn't choose another.
                let button = match m.scroll_button {
                    ScrollButton::None => None,
                    ScrollButton::Middle => Some(0x112),
                    ScrollButton::Right => Some(0x111),
                    ScrollButton::Back => Some(0x113),
                    ScrollButton::Forward => Some(0x114),
                };
                match button {
                    Some(b) => {
                        let _ = d.config_scroll_set_method(Scroll::OnButtonDown);
                        let _ = d.config_scroll_set_button(b);
                    }
                    None => {
                        if let Some(usual) = d.config_scroll_default_method() {
                            let _ = d.config_scroll_set_method(usual);
                        }
                        let _ = d.config_scroll_set_button(d.config_scroll_default_button());
                    }
                }
                let lock = if m.scroll_button_lock { ScrollButtonLockState::Enabled } else { ScrollButtonLockState::Disabled };
                let _ = d.config_scroll_set_button_lock(lock);
            }
        }
        let mut on = own.enabled.unwrap_or(true);
        if pad {
            let t = &self.set.touchpad;
            let _ = d.config_tap_set_enabled(own.tap_to_click.unwrap_or(t.tap_to_click));
            let _ = d.config_tap_set_drag_enabled(t.tap_and_drag);
            let _ = d.config_tap_set_drag_lock_enabled(if t.drag_lock { DragLockState::EnabledTimeout } else { DragLockState::Disabled });
            let _ = d.config_tap_set_button_map(match t.tap_buttons {
                TapButtons::RightThenMiddle => TapButtonMap::LeftRightMiddle,
                TapButtons::MiddleThenRight => TapButtonMap::LeftMiddleRight,
            });
            let _ = d.config_dwt_set_enabled(t.off_while_typing);
            let _ = d.config_click_set_method(match t.click {
                ClickMethod::Fingers => Click::Clickfinger,
                ClickMethod::Corners => Click::ButtonAreas,
            });
            let _ = d.config_scroll_set_method(match t.scroll {
                ScrollMethod::TwoFingers => Scroll::TwoFinger,
                ScrollMethod::Edge => Scroll::Edge,
                ScrollMethod::None => Scroll::NoScroll,
            });
            on = on && t.enabled && !(t.off_with_mouse && self.input.devices.iter().any(is_mouse));
        }
        let _ = d.config_send_events_set_mode(if on { SendEventsMode::ENABLED } else { SendEventsMode::DISABLED });
    }
}

/// The strip with title and buttons.
pub fn title_bar(w: &Win) -> Rect {
    if w.style.over > 0 {
        return rect(w.rect.loc.x, w.rect.loc.y, w.rect.size.w, w.style.over);
    }
    rect(w.rect.loc.x, w.rect.loc.y - w.style.title, w.rect.size.w, w.style.title)
}

pub fn doing(b: &Bind) -> Doing {
    Doing {
        action: b.action,
        to: b.to.clone(),
        app: b.app.clone(),
        run: b.run.clone(),
        amount: b.amount,
        window: None,
        then: b.then.clone(),
    }
}
