// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole desktop in one window of another desktop, for development.

use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::RenderElementStates;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::{ImportDma, ImportMemWl};
use smithay::backend::winit::{self, WinitEvent, WinitGraphicsBackend};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::utils::Transform;
use smithay::wayland::dmabuf::DmabufFeedbackBuilder;
use tracing::warn;

use super::{Backend, Drawn};
use crate::render::For;
use crate::state::State;

pub const NAME: &str = "window";

pub struct Nested {
    backend: WinitGraphicsBackend<GlesRenderer>,
    tracker: OutputDamageTracker,
}

pub fn start(state: &mut State) -> Result<(), Box<dyn std::error::Error>> {
    let size = std::env::var("ITERUM_WINDOW_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1280.0, 800.0));
    let attributes = smithay::reexports::winit::window::WindowAttributes::default()
        .with_surface_size(smithay::reexports::winit::dpi::LogicalSize::new(size.0, size.1))
        .with_title("IterumOS");
    let (mut backend, events) = winit::init_from_attributes::<GlesRenderer>(attributes)?;
    state.proto.shm.update_formats(backend.renderer().shm_formats());
    let formats = backend.renderer().dmabuf_formats();
    let dh = state.dh.clone();
    // The same version of the protocol as on a real screen, though here no graphics card stands behind it.
    // Some programs, such as screen recorders, take nothing older.
    match DmabufFeedbackBuilder::new(0, formats.iter().copied().collect::<Vec<_>>()).build() {
        Ok(f) => drop(state.proto.dmabuf.create_global_with_default_feedback::<State>(&dh, &f)),
        Err(_) => drop(state.proto.dmabuf.create_global::<State>(&dh, formats)),
    }

    let output = Output::new(
        NAME.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "IterumOS".into(),
            model: "Window".into(),
            serial_number: String::new(),
        },
    );
    let mode = Mode { size: backend.window_size(), refresh: 60_000 };
    output.change_current_state(Some(mode), None, None, None);
    output.set_preferred(mode);
    let tracker = OutputDamageTracker::new(mode.size, 1.0, Transform::Flipped180);
    state.backend = Backend::Window(Nested { backend, tracker });
    state.add_screen(output);
    // More screens that nobody sees, to try what happens with several: ITERUM_MORE_SCREENS=1024x768,1920x1080
    for (n, size) in std::env::var("ITERUM_MORE_SCREENS").unwrap_or_default().split(',').enumerate() {
        let Some(size) = size.split_once('x').and_then(|(w, h)| Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))) else { continue };
        let o = Output::new(
            format!("Unseen-{}", n + 1),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "IterumOS".into(),
                model: format!("Unseen {}", n + 1),
                serial_number: String::new(),
            },
        );
        let mode = Mode { size: size.into(), refresh: 60_000 };
        o.add_mode(Mode { size: (800, 600).into(), refresh: 60_000 });
        o.change_current_state(Some(mode), None, None, None);
        o.set_preferred(mode);
        state.add_screen(o);
    }

    state.handle.insert_source(events, |event, (), state| match event {
        WinitEvent::Resized { size, .. } => {
            let mode = Mode { size, refresh: 60_000 };
            if let Some(o) = state.screen(NAME).map(|s| s.output.clone()) {
                if let Some(old) = o.current_mode() {
                    o.delete_mode(old);
                }
                o.change_current_state(Some(mode), None, None, None);
                o.set_preferred(mode);
            }
            if let Backend::Window(w) = &mut state.backend {
                w.tracker = OutputDamageTracker::new(size, 1.0, Transform::Flipped180);
            }
            state.apply_screens();
        }
        WinitEvent::Input(e) => state.input_event(e),
        WinitEvent::Redraw => state.redraw_all(),
        WinitEvent::CloseRequested => state.running = false,
        WinitEvent::Focus(_) => {}
    })?;
    Ok(())
}

impl Nested {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        self.backend.renderer()
    }

    pub fn draw(&mut self, state: &mut State, name: &str) -> (Drawn, Option<RenderElementStates>) {
        if name != NAME {
            return (Drawn::Shown, None);
        }
        self.backend.window().set_cursor_visible(false);
        let (elements, back) = state.scene(self.backend.renderer(), name, For::Screen);
        let toned = state.toned(self.backend.renderer(), name, &elements, back);
        let result = {
            let (renderer, mut frame) = match self.backend.bind() {
                Ok(b) => b,
                Err(e) => {
                    warn!("Can't draw: {e}");
                    return (Drawn::Failed, None);
                }
            };
            match toned {
                Some((e, states)) => self.tracker.render_output(renderer, &mut frame, 0, &e, back).map(|r| (r.damage.cloned(), states)),
                None => self.tracker.render_output(renderer, &mut frame, 0, &elements, back).map(|r| (r.damage.cloned(), r.states)),
            }
        };
        match result {
            Ok((damage, states)) => {
                let Some(d) = damage else { return (Drawn::Same, Some(states)) };
                if let Err(e) = self.backend.submit(Some(&d)) {
                    warn!("Can't show the picture: {e}");
                    return (Drawn::Failed, None);
                }
                (Drawn::Shown, Some(states))
            }
            Err(e) => {
                warn!("Can't draw: {e}");
                (Drawn::Failed, None)
            }
        }
    }
}
