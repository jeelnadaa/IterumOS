// SPDX-License-Identifier: GPL-3.0-or-later
//! A pointer that a program moves, `wlr-virtual-pointer`. Seeing and using this PC from another one needs it, and so does
//! everybody who moves the pointer with their head or eyes.
//!
//! Programs in a sandbox don't see it: they could click on everything.

use std::sync::Mutex;

use smithay::backend::input::{Axis, AxisRelativeDirection, AxisSource, ButtonState, InputTime};
use smithay::input::pointer::AxisFrame;
use smithay::output::{Output, WeakOutput};
use smithay::reexports::wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_manager_v1::{
    self, ZwlrVirtualPointerManagerV1,
};
use smithay::reexports::wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::{self, ZwlrVirtualPointerV1};
use smithay::reexports::wayland_server::protocol::wl_pointer;
use smithay::reexports::wayland_server::{Client, DataInit, DisplayHandle, New, WEnum};
use smithay::utils::{Logical, Point};
use smithay::wayland::{Dispatch2, GlobalDispatch2};

use crate::screencopy::Filter;
use crate::state::State;

pub struct Manager;

/// What was told since the last `frame`. Everything of one frame belongs together.
#[derive(Debug, Default)]
struct Waiting {
    move_by: Option<(f64, f64)>,
    /// A share of the screen, or of all together.
    move_to: Option<(f64, f64)>,
    buttons: Vec<(u32, bool)>,
    /// Across and down: how far, and how many steps of a wheel.
    scroll: [Option<(f64, i32)>; 2],
    stop: [bool; 2],
    source: Option<AxisSource>,
}

pub struct Pointer {
    screen: Option<WeakOutput>,
    waiting: Mutex<Waiting>,
    /// Buttons that are down. They go up when the program goes away, or a window would hang on the pointer.
    down: Mutex<Vec<u32>>,
}

pub fn offer(dh: &DisplayHandle, may: fn(&Client) -> bool) {
    dh.create_global::<State, ZwlrVirtualPointerManagerV1, _>(2, Filter(may));
}

impl GlobalDispatch2<ZwlrVirtualPointerManagerV1, State> for Filter {
    fn bind(&self, _: &mut State, _: &DisplayHandle, _: &Client, r: New<ZwlrVirtualPointerManagerV1>, init: &mut DataInit<'_, State>) {
        init.init(r, Manager);
    }

    fn can_view(&self, client: &Client) -> bool {
        (self.0)(client)
    }
}

impl Dispatch2<ZwlrVirtualPointerManagerV1, State> for Manager {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &ZwlrVirtualPointerManagerV1,
        request: zwlr_virtual_pointer_manager_v1::Request,
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        use zwlr_virtual_pointer_manager_v1::Request as R;
        let (id, screen) = match request {
            R::CreateVirtualPointer { id, .. } => (id, None),
            R::CreateVirtualPointerWithOutput { id, output, .. } => {
                (id, output.as_ref().and_then(Output::from_resource).map(|o| o.downgrade()))
            }
            _ => return,
        };
        init.init(id, Pointer { screen, waiting: Mutex::default(), down: Mutex::default() });
    }
}

fn way(a: WEnum<wl_pointer::Axis>) -> Option<usize> {
    match a {
        WEnum::Value(wl_pointer::Axis::HorizontalScroll) => Some(0),
        WEnum::Value(wl_pointer::Axis::VerticalScroll) => Some(1),
        _ => None,
    }
}

impl Dispatch2<ZwlrVirtualPointerV1, State> for Pointer {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &ZwlrVirtualPointerV1,
        request: zwlr_virtual_pointer_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use zwlr_virtual_pointer_v1::Request as R;
        let Ok(mut w) = self.waiting.lock() else { return };
        let share = |v: u32, of: u32| (of > 0).then(|| (f64::from(v) / f64::from(of)).clamp(0.0, 1.0));
        match request {
            R::Motion { dx, dy, .. } if dx.is_finite() && dy.is_finite() => {
                let (x, y) = w.move_by.unwrap_or_default();
                w.move_by = Some((x + dx, y + dy));
            }
            R::MotionAbsolute { x, y, x_extent, y_extent, .. } => w.move_to = share(x, x_extent).zip(share(y, y_extent)),
            R::Button { button, state: WEnum::Value(s), .. } => w.buttons.push((button, s == wl_pointer::ButtonState::Pressed)),
            R::Axis { axis, value, .. } if value.is_finite() => {
                if let Some(i) = way(axis) {
                    let old = w.scroll[i].unwrap_or_default();
                    w.scroll[i] = Some((old.0 + value, old.1));
                }
            }
            R::AxisDiscrete { axis, value, discrete, .. } if value.is_finite() => {
                if let Some(i) = way(axis) {
                    let old = w.scroll[i].unwrap_or_default();
                    w.scroll[i] = Some((old.0 + value, old.1.saturating_add(discrete)));
                }
            }
            R::AxisStop { axis, .. } => {
                if let Some(i) = way(axis) {
                    w.stop[i] = true;
                }
            }
            R::AxisSource { axis_source } => {
                w.source = match axis_source {
                    WEnum::Value(wl_pointer::AxisSource::Finger) => Some(AxisSource::Finger),
                    WEnum::Value(wl_pointer::AxisSource::Continuous) => Some(AxisSource::Continuous),
                    _ => Some(AxisSource::Wheel),
                }
            }
            R::Frame => {
                let w = std::mem::take(&mut *w);
                self.apply(state, w);
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut State, _: smithay::reexports::wayland_server::backend::ClientId, _: &ZwlrVirtualPointerV1) {
        for b in self.down.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default() {
            state.pointer_button(b, ButtonState::Released, InputTime::now());
        }
    }
}

impl Pointer {
    fn apply(&self, state: &mut State, w: Waiting) {
        state.activity();
        let time = InputTime::now();
        if let Some((x, y)) = w.move_to {
            let one = self.screen.as_ref().and_then(WeakOutput::upgrade).and_then(|o| state.screen_of(&o)).map(|s| s.rect);
            let all = || state.screens.iter().map(|s| s.rect).reduce(|a, b| a.merge(b));
            if let Some(r) = one.or_else(all) {
                let r = r.to_f64();
                state.point_at((r.loc.x + x * r.size.w, r.loc.y + y * r.size.h).into(), time);
            }
        }
        if let Some((x, y)) = w.move_by {
            let at: Point<f64, Logical> = state.pointer.current_location();
            state.point_at(at + Point::from((x, y)), time);
        }
        for (button, down) in w.buttons {
            if let Ok(mut d) = self.down.lock() {
                d.retain(|b| *b != button);
                if down {
                    d.push(button);
                }
            }
            state.pointer_button(button, if down { ButtonState::Pressed } else { ButtonState::Released }, time);
        }
        if w.scroll.iter().any(Option::is_some) || w.stop.contains(&true) {
            let source = w.source.unwrap_or(AxisSource::Wheel);
            let mut frame = AxisFrame::new(time).source(source);
            for (i, a) in [Axis::Horizontal, Axis::Vertical].into_iter().enumerate() {
                if let Some((v, steps)) = w.scroll[i] {
                    frame = frame.relative_direction(a, AxisRelativeDirection::Identical).value(a, v);
                    if source == AxisSource::Wheel {
                        // Programs count a wheel in parts of 120. Who doesn't tell steps moves 15 for each.
                        let n = if steps == 0 { (v / 15.0 * 120.0) as i32 } else { steps.saturating_mul(120) };
                        frame = frame.v120(a, n);
                    }
                }
                if w.stop[i] {
                    frame = frame.stop(a);
                }
            }
            let pointer = state.pointer.clone();
            pointer.axis(state, frame);
            pointer.frame(state);
        }
    }
}
