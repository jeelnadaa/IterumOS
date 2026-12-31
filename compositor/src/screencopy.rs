// SPDX-License-Identifier: GPL-3.0-or-later
//! The older way to capture a screen, `wlr-screencopy`. Our own tools use the newer one in `capture.rs`, but
//! many programs for Linux know only this, such as `grim` and `wf-recorder`.

use std::sync::atomic::{AtomicBool, Ordering};

use iterum_ipc::Target;
use smithay::output::{Output, WeakOutput};
use smithay::reexports::wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::{self, Flags, ZwlrScreencopyFrameV1};
use smithay::reexports::wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1};
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_shm::Format;
use smithay::reexports::wayland_server::{Client, DataInit, DisplayHandle, New, Resource};
use smithay::utils::{Physical, Rectangle};
use smithay::wayland::shm::with_buffer_contents;
use smithay::wayland::{Dispatch2, GlobalDispatch2};

use crate::capture::fill;
use crate::state::State;

const VERSION: u32 = 3;

/// Says which programs may see it. Those in a sandbox go through the portal, which asks the user.
pub struct Filter(pub fn(&Client) -> bool);

pub struct Manager;

/// One picture somebody asked for.
pub struct Wish {
    output: WeakOutput,
    /// The part of the screen in its own pixels.
    area: Rectangle<i32, Physical>,
    pointer: bool,
    used: AtomicBool,
}

pub fn offer(dh: &DisplayHandle, may: fn(&Client) -> bool) {
    dh.create_global::<State, ZwlrScreencopyManagerV1, _>(VERSION, Filter(may));
}

impl GlobalDispatch2<ZwlrScreencopyManagerV1, State> for Filter {
    fn bind(&self, _: &mut State, _: &DisplayHandle, _: &Client, r: New<ZwlrScreencopyManagerV1>, init: &mut DataInit<'_, State>) {
        init.init(r, Manager);
    }

    fn can_view(&self, client: &Client) -> bool {
        (self.0)(client)
    }
}

impl Dispatch2<ZwlrScreencopyManagerV1, State> for Manager {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        use zwlr_screencopy_manager_v1::Request as R;
        let (id, pointer, output, part) = match request {
            R::CaptureOutput { frame, overlay_cursor, output } => (frame, overlay_cursor, output, None),
            R::CaptureOutputRegion { frame, overlay_cursor, output, x, y, width, height } => {
                (frame, overlay_cursor, output, Some((x, y, width, height)))
            }
            _ => return,
        };
        let output = Output::from_resource(&output);
        let screen = output.as_ref().and_then(|o| state.screen_of(o));
        let area = screen.and_then(|s| {
            let k = s.scale();
            let all: Rectangle<i32, Physical> = Rectangle::from_size(s.rect.size.to_physical_precise_round(k));
            match part {
                None => Some(all),
                // It is given in the units of the desktop, and may reach over the edge.
                Some((x, y, w, h)) => {
                    let r = Rectangle::<i32, smithay::utils::Logical>::new((x, y).into(), (w, h).into()).to_physical_precise_round(k);
                    all.intersection(r).filter(|r| r.size.w > 0 && r.size.h > 0)
                }
            }
        });
        let wish = Wish {
            output: output.as_ref().map(Output::downgrade).unwrap_or_default(),
            area: area.unwrap_or_default(),
            pointer: pointer != 0,
            used: AtomicBool::new(false),
        };
        let frame = init.init(id, wish);
        let Some(area) = area else {
            frame.failed();
            return;
        };
        let (w, h) = (area.size.w as u32, area.size.h as u32);
        frame.buffer(Format::Xrgb8888, w, h, w * 4);
        if frame.version() >= 3 {
            frame.buffer_done();
        }
    }
}

impl Dispatch2<ZwlrScreencopyFrameV1, State> for Wish {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        frame: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use zwlr_screencopy_frame_v1::Request as R;
        let (buffer, wait) = match request {
            R::Copy { buffer } => (buffer, false),
            // The program only wants to hear of it when something is different.
            R::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        if self.used.swap(true, Ordering::Relaxed) {
            frame.post_error(zwlr_screencopy_frame_v1::Error::AlreadyUsed, "A frame gives one picture.");
            return;
        }
        let right = with_buffer_contents(&buffer, |_, _, info| {
            info.width == self.area.size.w && info.height == self.area.size.h && info.stride >= info.width * 4
        });
        if !matches!(right, Ok(true)) {
            frame.post_error(zwlr_screencopy_frame_v1::Error::InvalidBuffer, "The buffer isn't like the one that was described.");
            return;
        }
        if wait {
            state.captures.copies.push((frame.clone(), buffer));
        } else {
            give(state, frame, self, &buffer, false);
        }
    }

    fn destroyed(&self, state: &mut State, _: smithay::reexports::wayland_server::backend::ClientId, frame: &ZwlrScreencopyFrameV1) {
        state.captures.copies.retain(|(f, _)| f != frame);
    }
}

fn give(state: &mut State, frame: &ZwlrScreencopyFrameV1, wish: &Wish, buffer: &WlBuffer, damage: bool) {
    let name = wish.output.upgrade().map(|o| o.name());
    let picture = name.and_then(|n| state.picture_of(&Target::Screen(n), wish.pointer).ok());
    // A screen that changed its size meanwhile doesn't fit any more, and the program asks again.
    let done = picture.is_some_and(|p| fill(buffer, &p, (wish.area.loc.x, wish.area.loc.y)));
    if !done {
        frame.failed();
        return;
    }
    frame.flags(Flags::empty());
    if damage && frame.version() >= 2 {
        frame.damage(0, 0, wish.area.size.w as u32, wish.area.size.h as u32);
    }
    let now = state.now();
    let s = now.as_secs();
    frame.ready((s >> 32) as u32, s as u32, now.subsec_nanos());
}

impl State {
    /// Hands out pictures of a screen that was just drawn.
    pub fn serve_copies(&mut self, screen: &str) {
        if self.captures.copies.is_empty() {
            return;
        }
        let of = |f: &ZwlrScreencopyFrameV1| f.data::<Wish>().and_then(|w| w.output.upgrade()).is_none_or(|o| o.name() == screen);
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.captures.copies).into_iter().partition(|(f, _)| of(f));
        self.captures.copies = later;
        for (frame, buffer) in now {
            let f = frame.clone();
            if let Some(wish) = f.data::<Wish>() {
                give(self, &frame, wish, &buffer, true);
            }
        }
    }
}
