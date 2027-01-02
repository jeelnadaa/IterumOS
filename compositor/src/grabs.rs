// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving and resizing windows with the mouse or a finger.

use smithay::input::pointer::{
    AxisFrame, ButtonEvent, CursorIcon, Focus, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
    GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent, GestureSwipeUpdateEvent, GrabStartData, MotionEvent,
    PointerGrab, PointerInnerHandle, RelativeMotionEvent,
};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State as Toplevel;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, SERIAL_COUNTER};

use iterum_components::TabDrop;

use crate::geometry::{Rect, Snap, edge, rect};
use crate::state::State;
use crate::windows::{Place, Resizing};

/// Which edges follow the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub fn cursor(self) -> CursorIcon {
        match (self.left, self.right, self.top, self.bottom) {
            (true, _, true, _) => CursorIcon::NwResize,
            (_, true, true, _) => CursorIcon::NeResize,
            (true, _, _, true) => CursorIcon::SwResize,
            (_, true, _, true) => CursorIcon::SeResize,
            (true, ..) | (_, true, ..) => CursorIcon::EwResize,
            _ => CursorIcon::NsResize,
        }
    }
}

enum What {
    /// `held` is where on the title bar the pointer is, as a share of the width.
    Move {
        held: f64,
        moved: bool,
    },
    Resize(Edges),
}

pub struct Drag {
    start: GrabStartData<State>,
    id: u64,
    from: Rect,
    what: What,
}

type Under = Option<(WlSurface, Point<f64, Logical>)>;

impl PointerGrab<State> for Drag {
    fn motion(&mut self, state: &mut State, handle: &mut PointerInnerHandle<'_, State>, _: Under, event: &MotionEvent) {
        // Programs don't see the pointer while a window is dragged.
        handle.motion(state, None, event);
        let delta = event.location - self.start.location;
        match &mut self.what {
            What::Move { held, moved } => {
                // A click that slips a little is still a click.
                if !*moved && delta.x.abs() < 4.0 && delta.y.abs() < 4.0 {
                    return;
                }
                if !*moved {
                    *moved = true;
                    state.begin_move(self.id, *held, event.location, &mut self.from, &mut self.start.location);
                }
                let delta = event.location - self.start.location;
                state.drag_to(self.id, self.from.loc + delta.to_i32_round(), event.location);
            }
            What::Resize(edges) => state.resize_to(self.id, self.from, *edges, delta.to_i32_round()),
        }
    }

    fn relative_motion(
        &mut self,
        state: &mut State,
        handle: &mut PointerInnerHandle<'_, State>,
        focus: Under,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(state, focus, event);
    }

    fn button(&mut self, state: &mut State, handle: &mut PointerInnerHandle<'_, State>, event: &ButtonEvent) {
        handle.button(state, event);
        if handle.current_pressed().is_empty() {
            handle.unset_grab(self, state, event.serial, event.time, true);
        }
    }

    fn axis(&mut self, state: &mut State, handle: &mut PointerInnerHandle<'_, State>, details: AxisFrame) {
        handle.axis(state, details);
    }
    fn frame(&mut self, state: &mut State, handle: &mut PointerInnerHandle<'_, State>) {
        handle.frame(state);
    }
    fn gesture_swipe_begin(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GestureSwipeBeginEvent) {
        h.gesture_swipe_begin(s, e);
    }
    fn gesture_swipe_update(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GestureSwipeUpdateEvent) {
        h.gesture_swipe_update(s, e);
    }
    fn gesture_swipe_end(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GestureSwipeEndEvent) {
        h.gesture_swipe_end(s, e);
    }
    fn gesture_pinch_begin(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GesturePinchBeginEvent) {
        h.gesture_pinch_begin(s, e);
    }
    fn gesture_pinch_update(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GesturePinchUpdateEvent) {
        h.gesture_pinch_update(s, e);
    }
    fn gesture_pinch_end(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GesturePinchEndEvent) {
        h.gesture_pinch_end(s, e);
    }
    fn gesture_hold_begin(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GestureHoldBeginEvent) {
        h.gesture_hold_begin(s, e);
    }
    fn gesture_hold_end(&mut self, s: &mut State, h: &mut PointerInnerHandle<'_, State>, e: &GestureHoldEndEvent) {
        h.gesture_hold_end(s, e);
    }

    fn start_data(&self) -> &GrabStartData<State> {
        &self.start
    }

    fn unset(&mut self, state: &mut State) {
        match self.what {
            What::Move { moved, .. } if moved => state.end_move(self.id),
            What::Move { .. } => {}
            What::Resize(_) => state.end_resize(self.id),
        }
        state.own_cursor = None;
        state.redraw_all();
    }
}

impl State {
    fn grab_start(&self, button: Option<u32>) -> GrabStartData<State> {
        self.pointer.grab_start_data().unwrap_or_else(|| GrabStartData {
            focus: None,
            button: button.unwrap_or(0x110),
            location: self.pointer.current_location(),
        })
    }

    /// Follows the pointer with a window. `by_program` means the program asked, so a button must be down.
    pub fn start_move(&mut self, id: u64, by_program: bool) {
        let Some(w) = self.win(id) else { return };
        if w.fullscreen || (by_program && self.input.buttons.is_empty()) {
            return;
        }
        let start = self.grab_start(self.input.buttons.first().copied());
        let from = w.rect;
        let held = (start.location.x - f64::from(from.loc.x)) / f64::from(from.size.w.max(1));
        let grab = Drag { start, id, from, what: What::Move { held: held.clamp(0.0, 1.0), moved: false } };
        self.focus(id);
        self.own_cursor = Some(CursorIcon::Grabbing);
        self.pointer.clone().set_grab(self, grab, SERIAL_COUNTER.next_serial(), Focus::Clear);
    }

    pub fn start_resize(&mut self, id: u64, edges: Edges) {
        let Some(w) = self.win(id) else { return };
        if w.fullscreen || w.place == Place::Maximized || self.input.buttons.is_empty() {
            return;
        }
        let from = w.rect;
        let start = self.grab_start(self.input.buttons.first().copied());
        if let Some(w) = self.win_mut(id) {
            w.resizing = Some(Resizing {
                left: edges.left,
                top: edges.top,
                right_edge: from.loc.x + from.size.w,
                bottom_edge: from.loc.y + from.size.h,
                at: from.loc,
                last: None,
            });
            w.moving = None;
            w.toplevel().with_pending_state(|s| s.states.set(Toplevel::Resizing));
        }
        self.focus(id);
        self.own_cursor = Some(edges.cursor());
        self.pointer.clone().set_grab(
            self,
            Drag { start, id, from, what: What::Resize(edges) },
            SERIAL_COUNTER.next_serial(),
            Focus::Clear,
        );
    }

    /// Resizes at the corner closest to the pointer, for Super and the right button.
    pub fn start_resize_nearest(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let p = self.pointer.current_location();
        let (left, top) = (p.x < f64::from(w.rect.loc.x + w.rect.size.w / 2), p.y < f64::from(w.rect.loc.y + w.rect.size.h / 2));
        self.start_resize(id, Edges { left, right: !left, top, bottom: !top });
    }

    /// A drag really started. A maximized or snapped window gets its own size back under the pointer.
    fn begin_move(&mut self, id: u64, held: f64, at: Point<f64, Logical>, from: &mut Rect, start: &mut Point<f64, Logical>) {
        let Some(w) = self.win(id) else { return };
        if matches!(w.place, Place::Free) {
            return;
        }
        let tiled = w.tiled();
        let size = w.back.map_or(w.rect.size, |b| b.size);
        let above = w.rect.loc.y - at.y.round() as i32;
        let r = rect(at.x.round() as i32 - (f64::from(size.w) * held) as i32, at.y.round() as i32 + above, size.w, size.h);
        if tiled {
            self.input.dragged_tile = Some(id);
        }
        self.set_place(id, Place::Free);
        self.set_rect(id, r, false);
        if let Some(w) = self.win_mut(id) {
            w.moving = None;
        }
        *from = r;
        *start = at;
    }

    fn drag_to(&mut self, id: u64, loc: Point<i32, Logical>, pointer: Point<f64, Logical>) {
        let screen = self.screen_at(pointer).map(|s| (s.name.clone(), s.rect, s.desktop));
        let mut loc = loc;
        if self.set.snapping.to_windows {
            loc = self.stick(id, loc);
        }
        let set = self.set.snapping.clone();
        self.input.snap_to = None;
        let (soft, now) = (self.soft(), self.now());
        let Some(w) = self.win_mut(id) else { return };
        if let Some(soft) = soft {
            let by = (loc - w.rect.loc).to_f64();
            let size = w.rect.size.to_f64();
            let held = ((pointer.x - f64::from(w.rect.loc.x)) / size.w.max(1.0), (pointer.y - f64::from(w.rect.loc.y)) / size.h.max(1.0));
            let wobble = w.wobble.get_or_insert_with(|| Box::new(crate::render::wobble::Wobble::new(now)));
            // Never by more than a part of a small window, or it would fold over.
            wobble.pull((by.x, by.y), (held.0.clamp(0.0, 1.0), held.1.clamp(0.0, 1.0)), soft, (size.w.min(size.h) * 0.3).min(160.0));
        }
        w.rect.loc = loc;
        w.moving = None;
        if let Some((name, r, desktop)) = screen {
            if w.screen != name {
                w.screen = name;
                if w.hidden.is_none() {
                    w.desktop = desktop;
                }
            }
            if set.enabled && self.input.dragged_tile.is_none() {
                // Rounded down: a pointer pushed against the right edge is at 1279.9, which is still inside.
                self.input.snap_to = edge(pointer.to_i32_floor(), r, set.distance as i32, set.top_maximizes);
            }
        }
        self.redraw_all();
    }

    /// Pulls a window to the edges of its neighbours when it comes close.
    fn stick(&self, id: u64, loc: Point<i32, Logical>) -> Point<i32, Logical> {
        const NEAR: i32 = 12;
        let tab = self.tab_height();
        let Some(w) = self.win(id) else { return loc };
        let o = w.outer_of(rect(loc.x, loc.y, w.rect.size.w, w.rect.size.h), tab);
        let mut lines_x = vec![];
        let mut lines_y = vec![];
        let area = self.usable(&w.screen);
        for r in self.windows.iter().filter(|x| x.id != id && self.is_visible(x)).map(|x| x.outer(tab)).chain([area]) {
            lines_x.extend([r.loc.x, r.loc.x + r.size.w]);
            lines_y.extend([r.loc.y, r.loc.y + r.size.h]);
        }
        let pull = |lines: &[i32], a: i32, b: i32| {
            lines.iter().flat_map(|l| [l - a, l - b]).filter(|d| d.abs() <= NEAR).min_by_key(|d| d.abs()).unwrap_or(0)
        };
        (loc.x + pull(&lines_x, o.loc.x, o.loc.x + o.size.w), loc.y + pull(&lines_y, o.loc.y, o.loc.y + o.size.h)).into()
    }

    /// The window whose tabs or title a dragged window lies on.
    fn joins_at(&self, id: u64) -> Option<u64> {
        let p = self.pointer.current_location();
        let drop = self.set.tabs.drop;
        let on = |w: &&crate::windows::Win| w.id != id && self.is_visible(w) && w.outer(self.tab_height()).to_f64().contains(p);
        // Only the one in front: what lies behind another window isn't meant.
        let w = self.windows.iter().rev().find(on).filter(|_| drop != TabDrop::Never)?;
        let on_tabs = self.tab_places(w).iter().any(|(_, r)| r.to_f64().contains(p));
        let on_title = drop == TabDrop::OnTitle && p.y < f64::from(w.rect.loc.y);
        (on_tabs || on_title).then_some(w.id)
    }

    fn end_move(&mut self, id: u64) {
        self.dirty = true;
        if let Some(other) = self.joins_at(id) {
            self.input.dragged_tile = None;
            self.input.snap_to = None;
            self.join_tabs(id, other);
            return;
        }
        if self.input.dragged_tile.take() == Some(id) {
            // Dropped on another tile: goes beside it.
            let p = self.pointer.current_location();
            let target = self
                .windows
                .iter()
                .rev()
                .find(|w| w.id != id && w.tiled() && self.is_visible(w) && w.rect.to_f64().contains(p))
                .map(|w| w.id);
            let old = self.active;
            self.active = target.or(old);
            self.set_place(id, Place::Tiled);
            self.active = old;
            self.focus(id);
        }
        if let Some(s) = self.input.snap_to.take() {
            self.snap(id, s);
            if matches!(s, Snap::To(_)) {
                self.offer_rest(id);
            }
            return;
        }
        let tab = self.tab_height();
        if let Some(w) = self.win(id) {
            // The title bar must stay reachable.
            let r = crate::geometry::keep_reachable(w.outer(tab), self.usable(&w.screen));
            let moved = r.loc - w.outer(tab).loc;
            let r = rect(w.rect.loc.x + moved.x, w.rect.loc.y + moved.y, w.rect.size.w, w.rect.size.h);
            if moved != (0, 0).into() {
                self.set_rect(id, r, true);
            }
        }
        self.arrange_all();
    }

    fn resize_to(&mut self, id: u64, from: Rect, e: Edges, by: Point<i32, Logical>) {
        let Some(w) = self.win(id) else { return };
        if w.tiled() {
            let (dx, dy) = (by.x - self.input.resized.0, by.y - self.input.resized.1);
            self.input.resized = (by.x, by.y);
            use crate::geometry::Dir::*;
            if dx != 0 {
                self.resize_in(id, if e.left { Left } else { Right }, if e.left { -dx } else { dx });
            }
            if dy != 0 {
                self.resize_in(id, if e.top { Up } else { Down }, if e.top { -dy } else { dy });
            }
            return;
        }
        let (min, max) = w.limits();
        let mut size = from.size;
        if e.left || e.right {
            size.w = (from.size.w + if e.left { -by.x } else { by.x }).clamp(min.w.max(120), max.w);
        }
        if e.top || e.bottom {
            size.h = (from.size.h + if e.top { -by.y } else { by.y }).clamp(min.h.max(40), max.h);
        }
        if w.rule.keep_aspect == Some(true) && from.size.h > 0 {
            let ratio = f64::from(from.size.w) / f64::from(from.size.h);
            if e.left || e.right { size.h = (f64::from(size.w) / ratio) as i32 } else { size.w = (f64::from(size.h) * ratio) as i32 }
        }
        // The window's place follows once the program has drawn the new size.
        w.toplevel().with_pending_state(|s| s.size = Some(size));
        w.toplevel().send_pending_configure();
    }

    fn end_resize(&mut self, id: u64) {
        self.input.resized = (0, 0);
        let mut last = None;
        if let Some(w) = self.win_mut(id) {
            w.toplevel().with_pending_state(|s| s.states.unset(Toplevel::Resizing));
            last = w.toplevel().send_pending_configure();
            if let Some(r) = &mut w.resizing {
                r.last = last;
            }
            if let Place::Snapped(_) = w.place {
                // It has a size of its own now.
                w.place = Place::Free;
            }
        }
        self.restyle(id);
        self.tell_edges(id);
        // `resizing` stays until the program has drawn the last size, so the fixed edge doesn't jump. One that never
        // answers must not keep it.
        self.after(std::time::Duration::from_secs(5), move |state| {
            if let Some(w) = state.win_mut(id)
                && w.resizing.is_some_and(|r| r.last == last)
            {
                w.resizing = None;
            }
        });
        self.dirty = true;
    }
}
