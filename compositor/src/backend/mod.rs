// SPDX-License-Identifier: GPL-3.0-or-later
//! Where pictures go: real screens, or a window of another desktop.

pub mod screen;
pub mod window;

use std::time::Duration;

use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::renderer::ImportDma;
use smithay::backend::renderer::element::RenderElementStates;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::desktop::layer_map_for_output;
use smithay::desktop::utils::{
    OutputPresentationFeedback, surface_presentation_feedback_flags_from_states, take_presentation_feedback_surface_tree,
};
use smithay::output::{Mode, Output};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::wayland::compositor::{TraversalAction, with_surface_tree_downward};
use smithay::wayland::fifo::FifoBarrierCachedState;

use crate::screens::Redraw;
use crate::state::State;

#[allow(clippy::large_enum_variant)]
#[derive(Default)]
pub enum Backend {
    #[default]
    None,
    Window(window::Nested),
    Screen(screen::Cards),
}

pub enum Drawn {
    /// A new picture is on its way. We hear back when it is shown.
    Sent,
    /// A new picture is shown already.
    Shown,
    /// Nothing visible changed.
    Same,
    Failed,
}

impl State {
    /// Lends the renderer of the main graphics card. The backend is away meanwhile,
    /// so `f` can use the rest of the state freely.
    pub fn with_renderer<T>(&mut self, f: impl FnOnce(&mut Self, &mut GlesRenderer) -> T) -> Option<T> {
        let mut backend = std::mem::take(&mut self.backend);
        let result = match &mut backend {
            Backend::None => None,
            Backend::Window(w) => Some(f(self, w.renderer())),
            Backend::Screen(s) => s.main_renderer().map(|r| f(self, r)),
        };
        self.backend = backend;
        result
    }

    pub fn backend_set_mode(&mut self, screen: &str, mode: Mode) {
        let mut backend = std::mem::take(&mut self.backend);
        if let Backend::Screen(s) = &mut backend {
            s.set_mode(self, screen, mode);
        }
        self.backend = backend;
    }

    pub fn backend_early_import(&mut self, _: &WlSurface) {}

    pub fn backend_import(&mut self, dmabuf: &Dmabuf) -> bool {
        self.with_renderer(|_, r| r.import_dmabuf(dmabuf, None).is_ok()).unwrap_or(false)
    }

    pub fn backend_switch_vt(&mut self, vt: i32) {
        if let Backend::Screen(s) = &mut self.backend {
            s.switch_vt(vt);
        }
    }

    pub fn backend_power(&mut self, on: bool) {
        if let Backend::Screen(s) = &mut self.backend {
            s.power(on);
        }
    }

    pub fn backend_switch_off(&mut self, screen: &str) {
        if let Backend::Screen(s) = &mut self.backend {
            s.switch_off(screen);
        }
    }

    /// Draws every screen that asked for it.
    pub fn start_drawing(&mut self) {
        let due: Vec<String> = self.screens.iter().filter(|s| matches!(s.redraw, Redraw::Queued)).map(|s| s.name.clone()).collect();
        for name in due {
            self.draw(&name);
        }
    }

    fn draw(&mut self, name: &str) {
        let moving = self.step_animations(name);
        let began = std::time::Instant::now();
        let mut backend = std::mem::take(&mut self.backend);
        let (drawn, states) = match &mut backend {
            Backend::None => (Drawn::Failed, None),
            Backend::Window(w) => w.draw(self, name),
            Backend::Screen(s) => s.draw(self, name),
        };
        self.backend = backend;
        self.serve_captures(name);
        let wait = self.screen(name).map_or(Duration::from_millis(16), crate::screens::Screen::refresh);
        if matches!(drawn, Drawn::Sent | Drawn::Shown) {
            self.speeds.frame(began.elapsed(), wait);
            // In a window on another desktop, that one sets the pace, which says nothing about this PC.
            if matches!(drawn, Drawn::Sent) && !std::mem::replace(&mut self.seen, true) {
                self.first_picture();
            }
            if matches!(drawn, Drawn::Sent) && self.fit.picture(began, wait, moving) {
                self.fit_changed();
            }
        }
        let next = match drawn {
            Drawn::Sent => Redraw::Waiting { again: moving },
            Drawn::Shown | Drawn::Same | Drawn::Failed => {
                let n = name.to_string();
                let token = self
                    .handle
                    .insert_source(Timer::from_duration(wait), move |_, (), state| {
                        state.frame_passed(&n);
                        TimeoutAction::Drop
                    })
                    .ok();
                Redraw::Timer { token, again: moving }
            }
        };
        if let Some(s) = self.screen_mut(name) {
            s.redraw = next;
        }
        if matches!(drawn, Drawn::Sent | Drawn::Shown) {
            self.tell_programs(name, states.as_ref());
        }
        self.finish_lock();
    }

    /// The picture is on the screen, or the time for one has passed.
    pub fn frame_passed(&mut self, name: &str) {
        let was_timer = matches!(self.screen(name).map(|s| &s.redraw), Some(Redraw::Timer { .. }));
        if was_timer {
            self.tell_programs(name, None);
        }
        if let Some(s) = self.screen_mut(name) {
            s.redraw = match s.redraw {
                Redraw::Waiting { again: true } | Redraw::Timer { again: true, .. } | Redraw::Queued => Redraw::Queued,
                _ => Redraw::Idle,
            };
        }
    }

    /// Lets programs know it's time for their next picture.
    fn tell_programs(&mut self, name: &str, _: Option<&RenderElementStates>) {
        let Some(output) = self.screen(name).map(|s| s.output.clone()) else { return };
        let now = self.now();
        let here = |_: &WlSurface, _: &smithay::wayland::compositor::SurfaceData| Some(output.clone());
        // Windows that can't be seen still get a frame each second, so they don't stop entirely.
        let slow = Some(Duration::from_secs(1));
        let mut roots: Vec<WlSurface> = Vec::new();
        for w in self.windows.iter().filter(|w| w.screen == name) {
            if self.is_visible(w) {
                w.window.send_frame(&output, now, slow, here);
            } else {
                w.window.send_frame(&output, now, slow, |_, _| None);
            }
            roots.push(w.surface().clone());
        }
        for l in layer_map_for_output(&output).layers() {
            l.send_frame(&output, now, slow, here);
            roots.push(l.wl_surface().clone());
        }
        let mut others: Vec<WlSurface> = self.lock.surfaces.get(name).map(|l| l.wl_surface().clone()).into_iter().collect();
        if let smithay::input::pointer::CursorImageStatus::Surface(s) = &self.cursor {
            others.push(s.clone());
        }
        others.extend(self.dnd_icon.iter().map(|(s, _)| s.clone()));
        for s in &others {
            smithay::desktop::utils::send_frames_surface_tree(s, &output, now, slow, here);
        }
        roots.extend(others);
        self.release_fifo(&roots);
    }

    /// Lets programs that wait for "the next frame" continue.
    fn release_fifo(&mut self, roots: &[WlSurface]) {
        use smithay::reexports::wayland_server::Resource;
        use smithay::wayland::compositor::CompositorHandler;
        let mut clients = Vec::new();
        for root in roots {
            with_surface_tree_downward(
                root,
                (),
                |_, _, ()| TraversalAction::DoChildren(()),
                |surface, states, ()| {
                    if let Some(b) = states.cached_state.get::<FifoBarrierCachedState>().current().barrier.take() {
                        b.signal();
                        clients.extend(surface.client());
                    }
                },
                |_, _, ()| true,
            );
        }
        let dh = self.dh.clone();
        for c in clients {
            self.client_compositor_state(&c).blocker_cleared(self, &dh);
        }
    }

    pub fn feedback(&self, output: &Output, states: &RenderElementStates) -> OutputPresentationFeedback {
        let mut f = OutputPresentationFeedback::new(output);
        let name = output.name();
        let on = |_: &WlSurface, _: &smithay::wayland::compositor::SurfaceData| Some(output.clone());
        let flags =
            |s: &WlSurface, _: &smithay::wayland::compositor::SurfaceData| surface_presentation_feedback_flags_from_states(s, None, states);
        for w in self.windows.iter().filter(|w| w.screen == name && self.is_visible(w)) {
            take_presentation_feedback_surface_tree(w.surface(), &mut f, on, flags);
        }
        for l in layer_map_for_output(output).layers() {
            take_presentation_feedback_surface_tree(l.wl_surface(), &mut f, on, flags);
        }
        f
    }

    /// The PC only counts as locked once every screen has shown the lock screen.
    fn finish_lock(&mut self) {
        if self.lock.waiting_drawn
            && let Some(w) = self.lock.waiting.take()
        {
            w.lock();
        }
    }
}
