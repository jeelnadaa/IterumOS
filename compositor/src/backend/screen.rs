// SPDX-License-Identifier: GPL-3.0-or-later
//! Real screens, through the kernel's display interface (DRM).
//!
//! Everything is drawn on the main graphics card. A screen that is wired to
//! another card, as on many gaming laptops, gets the finished picture copied.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use smithay::backend::allocator::dmabuf::{AsDmabuf, Dmabuf};
use smithay::backend::allocator::format::FormatSet;
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::{Allocator, Buffer as Memory, Fourcc, Modifier};
use smithay::backend::drm::compositor::{FrameFlags, PrimaryPlaneElement, RenderFrameResult};
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements};
use smithay::backend::drm::{DrmDevice, DrmDeviceFd, DrmEvent, DrmEventMetadata, DrmEventTime, DrmNode, Framebuffer, NodeType};
use smithay::backend::egl::context::ContextPriority;
use smithay::backend::egl::{EGLContext, EGLDevice, EGLDisplay};
use smithay::backend::input::InputEvent;
use smithay::backend::libinput::{LibinputInputBackend, LibinputSessionInterface};
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::texture::TextureRenderElement;
use smithay::backend::renderer::element::{Id, Kind, RenderElementStates};
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::utils::DamageBag;
use smithay::backend::renderer::{Bind, Color32F, ImportDma, ImportEgl, ImportMemWl, Renderer};
use smithay::backend::session::libseat::LibSeatSession;
use smithay::backend::session::{Event as SessionEvent, Session};
use smithay::backend::udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu};
use smithay::desktop::utils::OutputPresentationFeedback;
use smithay::output::{Mode, Output, PhysicalProperties};
use smithay::reexports::calloop::RegistrationToken;
use smithay::reexports::drm::Device as _;
use smithay::reexports::drm::control::{ModeTypeFlags, connector, crtc};
use smithay::reexports::input::Libinput;
use smithay::reexports::rustix::fs::OFlags;
use smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind as Presented;
use smithay::utils::{Buffer, DeviceFd, Physical, Size, Transform};
use smithay::wayland::dmabuf::DmabufFeedbackBuilder;
use smithay::wayland::presentation::Refresh;
use smithay_drm_extras::display_info;
use smithay_drm_extras::drm_scanner::{DrmScanEvent, DrmScanner};
use tracing::{error, info, warn};

use super::{Backend, Drawn};
use crate::render::For;
use crate::state::State;

type Error = Box<dyn std::error::Error>;
type Feedback = Option<OutputPresentationFeedback>;
type Manager = DrmOutputManager<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, Feedback, DrmDeviceFd>;
type Surface = DrmOutput<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, Feedback, DrmDeviceFd>;
type Copied = TextureRenderElement<GlesTexture>;

/// The processor draws everything, as in many virtual machines.
pub static NO_GPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const FORMATS: [Fourcc; 2] = [Fourcc::Xrgb8888, Fourcc::Argb8888];

pub struct Cards {
    session: LibSeatSession,
    main: DrmNode,
    cards: HashMap<DrmNode, Card>,
    on: bool,
}

struct Card {
    renderer: GlesRenderer,
    manager: Manager,
    scanner: DrmScanner,
    outputs: HashMap<crtc::Handle, Out>,
    token: RegistrationToken,
    gbm: GbmDevice<DrmDeviceFd>,
}

struct Out {
    name: String,
    output: Output,
    surface: Surface,
    /// The screen waits for programs instead of the other way round.
    follows: bool,
    modes: Vec<smithay::reexports::drm::control::Mode>,
    copy: Option<Copy>,
}

/// The way of a picture from the main card to this one.
struct Copy {
    buffer: Dmabuf,
    texture: GlesTexture,
    tracker: OutputDamageTracker,
    id: Id,
    damage: DamageBag<i32, Buffer>,
    size: Size<i32, Physical>,
}

pub fn start(state: &mut State) -> Result<(), Error> {
    let (session, notifier) = LibSeatSession::new()
        .map_err(|e| format!("this login may not use the screen ({e}). Start it from a text login, not over the network"))?;
    let seat = session.seat();
    let udev = UdevBackend::new(&seat)?;

    let wanted = std::env::var("ITERUM_GPU").ok().map(std::path::PathBuf::from);
    let node = |p: &Path| DrmNode::from_path(p).ok();
    // The card that drives the screen while the PC starts is the main one.
    let main = wanted
        .as_deref()
        .and_then(node)
        .or_else(|| primary_gpu(&seat).ok().flatten().as_deref().and_then(node))
        .or_else(|| all_gpus(&seat).ok()?.iter().find_map(|p| node(p)));
    let main = main.ok_or("no graphics card was found")?;
    let main = main.node_with_type(NodeType::Primary).and_then(Result::ok).unwrap_or(main);

    let mut input = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    input.udev_assign_seat(&seat).map_err(|()| "the keyboard and mouse can't be used")?;

    let mut cards = Cards { session, main, cards: HashMap::new(), on: true };
    // The main card first, because the others draw with its help.
    let mut devices: Vec<(DrmNode, std::path::PathBuf)> =
        udev.device_list().filter_map(|(id, p)| Some((DrmNode::from_dev_id(id).ok()?, p.to_path_buf()))).collect();
    devices.sort_by_key(|(n, _)| *n != main);
    for (n, path) in &devices {
        if let Err(e) = cards.add_card(state, *n, path) {
            warn!("Graphics card {} can't be used: {e}", path.display());
        }
    }
    if !cards.cards.contains_key(&main) {
        // Better a slow card than no desktop.
        cards.main = *cards.cards.keys().next().ok_or("no graphics card could be started")?;
    }
    info!("Drawing on {}", cards.main);

    let dh = state.dh.clone();
    if let Some(r) = cards.main_renderer() {
        state.proto.shm.update_formats(r.shm_formats());
        let formats = r.dmabuf_formats();
        // Older programs ask for hardware drawing this way. Not every driver has it.
        let _ = r.bind_wl_display(&dh);
        let render = EGLDevice::device_for_display(r.egl_context().display())
            .ok()
            .and_then(|d| d.try_get_render_node().ok().flatten())
            .unwrap_or(cards.main);
        match DmabufFeedbackBuilder::new(render.dev_id(), formats).build() {
            Ok(f) => drop(state.proto.dmabuf.create_global_with_default_feedback::<State>(&dh, &f)),
            Err(e) => warn!("Programs will draw without the graphics card: {e}"),
        }
    }
    state.backend = Backend::Screen(cards);
    let nodes: Vec<DrmNode> = devices.iter().map(|(n, _)| *n).collect();
    for n in nodes {
        scan(state, n);
    }

    let mut keys = input.clone();
    state.handle.insert_source(LibinputInputBackend::new(input), |event, (), state| match event {
        InputEvent::DeviceAdded { device } => state.device_added(device),
        InputEvent::DeviceRemoved { device } => state.device_removed(&device),
        e => state.input_event(e),
    })?;
    state.handle.insert_source(notifier, move |event, (), state| match event {
        SessionEvent::PauseSession => {
            keys.suspend();
            if let Backend::Screen(c) = &mut state.backend {
                for card in c.cards.values_mut() {
                    card.manager.pause();
                }
            }
        }
        SessionEvent::ActivateSession => {
            if keys.resume().is_err() {
                error!("The keyboard and mouse didn't come back.");
            }
            if let Backend::Screen(c) = &mut state.backend {
                for card in c.cards.values_mut() {
                    if let Err(e) = card.manager.lock().activate(true) {
                        warn!("A graphics card didn't come back: {e}");
                    }
                }
            }
            for s in &mut state.screens {
                s.redraw = crate::screens::Redraw::Queued;
            }
        }
    })?;
    state.handle.insert_source(udev, |event, _, state| match event {
        UdevEvent::Added { device_id, path } => {
            if let Ok(n) = DrmNode::from_dev_id(device_id) {
                let mut backend = std::mem::take(&mut state.backend);
                if let Backend::Screen(c) = &mut backend
                    && let Err(e) = c.add_card(state, n, &path)
                {
                    warn!("Graphics card {} can't be used: {e}", path.display());
                }
                state.backend = backend;
                scan(state, n);
            }
        }
        UdevEvent::Changed { device_id } => {
            if let Ok(n) = DrmNode::from_dev_id(device_id) {
                scan(state, n);
            }
        }
        UdevEvent::Removed { device_id } => {
            if let Ok(n) = DrmNode::from_dev_id(device_id) {
                remove_card(state, n);
            }
        }
    })?;
    if state.screens.is_empty() {
        warn!("No screen is connected. The desktop waits for one.");
    }
    Ok(())
}

/// Finds screens that were connected or disconnected.
fn scan(state: &mut State, node: DrmNode) {
    let mut backend = std::mem::take(&mut state.backend);
    let mut added = Vec::new();
    let mut gone = Vec::new();
    if let Backend::Screen(cards) = &mut backend
        && let Some(card) = cards.cards.get_mut(&node)
    {
        let events: Vec<DrmScanEvent> = match card.scanner.scan_connectors(card.manager.device()) {
            Ok(r) => r.into_iter().collect(),
            Err(e) => {
                warn!("Screens can't be listed: {e}");
                vec![]
            }
        };
        for e in events {
            match e {
                DrmScanEvent::Connected { connector, crtc: Some(crtc) } => match card.connect(state, &connector, crtc) {
                    Ok(o) => added.push(o),
                    Err(e) => warn!("A screen can't be used: {e}"),
                },
                DrmScanEvent::Disconnected { crtc: Some(crtc), .. } => {
                    if let Some(o) = card.outputs.remove(&crtc) {
                        gone.push(o.output);
                    }
                }
                _ => {}
            }
        }
    }
    state.backend = backend;
    for o in gone {
        state.remove_screen(&o);
    }
    for o in added {
        state.add_screen(o);
    }
}

fn remove_card(state: &mut State, node: DrmNode) {
    let mut gone = Vec::new();
    if let Backend::Screen(cards) = &mut state.backend
        && let Some(card) = cards.cards.remove(&node)
    {
        for o in card.outputs.into_values() {
            gone.push(o.output);
        }
        state.handle.remove(card.token);
    }
    for o in gone {
        state.remove_screen(&o);
    }
}

impl Card {
    fn connect(&mut self, state: &State, connector: &connector::Info, crtc: crtc::Handle) -> Result<Output, Error> {
        let name = format!("{}-{}", connector.interface().as_str(), connector.interface_id());
        let device = self.manager.device();
        let info = display_info::for_connector(device, connector.handle());
        let (mm_w, mm_h) = connector.size().unwrap_or((0, 0));
        let output = Output::new(
            name.clone(),
            PhysicalProperties {
                size: (mm_w as i32, mm_h as i32).into(),
                subpixel: connector.subpixel().into(),
                make: info.as_ref().and_then(|i| i.make()).unwrap_or_default(),
                model: info.as_ref().and_then(|i| i.model()).unwrap_or_default(),
                serial_number: info.as_ref().and_then(|i| i.serial()).unwrap_or_default(),
            },
        );
        let modes = connector.modes().to_vec();
        for m in &modes {
            output.add_mode(Mode::from(*m));
        }
        let first = modes
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or(modes.first())
            .copied()
            .ok_or("it offers no resolution")?;
        output.set_preferred(first.into());
        // Start with the right mode, so the screen doesn't switch twice.
        let set = state.settings_for(&name, &format!("{} {}", output.physical_properties().make, output.physical_properties().model));
        let wanted = crate::screens::pick_mode(&set.mode, &output.modes(), Some(first.into()));
        let mode = wanted.and_then(|w| modes.iter().copied().find(|m| Mode::from(*m) == w)).unwrap_or(first);
        output.change_current_state(Some(mode.into()), None, None, None);

        let mut planes = device.planes(&crtc)?;
        let driver = device.get_driver().map(|d| d.name().to_string_lossy().to_lowercase()).unwrap_or_default();
        if driver.contains("nvidia") {
            // Smithay's example found that extra layers don't work on this driver.
            planes.overlay = vec![];
        }
        let surface = self.manager.lock().initialize_output::<_, crate::render::Elem>(
            crtc,
            mode,
            &[connector.handle()],
            &output,
            Some(planes),
            &mut self.renderer,
            &only_background(state, crtc),
        )?;
        self.outputs.insert(crtc, Out { name, output: output.clone(), surface, follows: false, modes, copy: None });
        Ok(output)
    }
}

impl Cards {
    pub fn main_renderer(&mut self) -> Option<&mut GlesRenderer> {
        self.cards.get_mut(&self.main).map(|c| &mut c.renderer)
    }

    pub fn switch_vt(&mut self, vt: i32) {
        if let Err(e) = self.session.change_vt(vt) {
            warn!("Can't switch to screen {vt}: {e}");
        }
    }

    pub fn power(&mut self, on: bool) {
        self.on = on;
        if !on {
            for o in self.cards.values_mut().flat_map(|c| c.outputs.values_mut()) {
                if let Err(e) = o.surface.with_compositor(|c| c.clear()) {
                    warn!("{} didn't turn off: {e}", o.name);
                }
            }
        }
    }

    /// The screen gets no signal any more, until something is drawn on it again.
    pub fn switch_off(&mut self, name: &str) {
        for o in self.cards.values_mut().flat_map(|c| c.outputs.values_mut()).filter(|o| o.name == name) {
            if let Err(e) = o.surface.with_compositor(|c| c.clear()) {
                warn!("{name} didn't turn off: {e}");
            }
            o.copy = None;
        }
    }

    pub fn set_mode(&mut self, state: &mut State, screen: &str, mode: Mode) {
        for card in self.cards.values_mut() {
            let Some(o) = card.outputs.values_mut().find(|o| o.name == screen) else { continue };
            let Some(m) = o.modes.iter().copied().find(|m| Mode::from(*m) == mode) else { continue };
            let back = only_background(state, o.surface.crtc());
            match o.surface.use_mode::<_, crate::render::Elem>(m, &mut card.renderer, &back) {
                Ok(()) => {
                    o.output.change_current_state(Some(mode), None, None, None);
                    o.copy = None;
                }
                Err(e) => warn!("{screen} can't use {}x{}: {e}", mode.size.w, mode.size.h),
            }
        }
        state.redraw_all();
    }

    fn add_card(&mut self, state: &mut State, node: DrmNode, path: &Path) -> Result<(), Error> {
        if self.cards.contains_key(&node) {
            return Ok(());
        }
        let fd = self.session.open(path, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK)?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        // What the start animation left on the screen stays until our first picture.
        let (drm, events) = DrmDevice::new(fd.clone(), false)?;
        let gbm = GbmDevice::new(fd)?;
        // SAFETY: the display and its context are used from this thread only, and the
        // GBM device they are made from lives as long as the card.
        #[allow(unsafe_code)]
        let renderer = unsafe {
            let display = EGLDisplay::new(gbm.clone())?;
            if EGLDevice::device_for_display(&display).is_ok_and(|d| d.is_software()) {
                info!("{} has no 3D driver, so the processor draws", path.display());
                NO_GPU.store(true, std::sync::atomic::Ordering::Relaxed);
                state.fit.no_graphics_chip();
            }
            // High priority keeps the desktop smooth while a game is busy.
            let context = EGLContext::new_with_priority(&display, ContextPriority::High).or_else(|_| EGLContext::new(&display))?;
            GlesRenderer::new(context)?
        };
        let formats: FormatSet = renderer.egl_context().dmabuf_render_formats().clone();
        let allocator = GbmAllocator::new(gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
        let exporter = GbmFramebufferExporter::new(gbm.clone(), node.into());
        let manager = DrmOutputManager::new(drm, allocator, exporter, Some(gbm.clone()), FORMATS.iter().copied(), formats);
        let token = state.handle.insert_source(events, move |event, meta, state| match event {
            DrmEvent::VBlank(crtc) => shown(state, node, crtc, meta.as_ref()),
            DrmEvent::Error(e) => warn!("Graphics: {e}"),
        })?;
        self.cards.insert(node, Card { renderer, manager, scanner: DrmScanner::new(), outputs: HashMap::new(), token, gbm });
        Ok(())
    }

    pub fn draw(&mut self, state: &mut State, name: &str) -> (Drawn, Option<RenderElementStates>) {
        if !self.on || state.screen(name).is_none() {
            return (Drawn::Failed, None);
        }
        let Some((node, crtc)) =
            self.cards.iter().find_map(|(n, c)| c.outputs.iter().find(|(_, o)| o.name == name).map(|(crtc, _)| (*n, *crtc)))
        else {
            return (Drawn::Failed, None);
        };
        if node != self.main {
            return self.draw_copied(state, name, node, crtc);
        }
        let Some(card) = self.cards.get_mut(&node) else { return (Drawn::Failed, None) };
        let (elements, back) = state.scene(&mut card.renderer, name, For::Screen);
        if state.waits_for_first_picture() {
            return (Drawn::Same, None);
        }
        let follow = state.follows_programs(name);
        let toned = state.toned(&mut card.renderer, name, &elements, back);
        let Some(out) = card.outputs.get_mut(&crtc) else { return (Drawn::Failed, None) };
        if out.follows != follow {
            out.follows = follow;
            // A screen that can't do it says so once, and goes on as before.
            if let Err(e) = out.surface.with_compositor(|c| c.use_vrr(follow)) {
                info!("{name} can't follow the speed of programs: {e}");
            }
        }
        let result = match toned {
            Some((e, states)) => out.surface.render_frame(&mut card.renderer, &e, back, FrameFlags::DEFAULT).map(|r| {
                wait_until_drawn(&r);
                (r.is_empty, states)
            }),
            None => out.surface.render_frame(&mut card.renderer, &elements, back, FrameFlags::DEFAULT).map(|r| {
                wait_until_drawn(&r);
                (r.is_empty, r.states)
            }),
        }
        .map_err(|e| e.to_string());
        match result {
            Ok((true, states)) => (Drawn::Same, Some(states)),
            Ok((false, states)) => {
                let feedback = state.feedback(&out.output, &states);
                match out.surface.queue_frame(Some(feedback)) {
                    Ok(()) => (Drawn::Sent, Some(states)),
                    Err(e) => {
                        warn!("{name}: {e}");
                        (Drawn::Failed, None)
                    }
                }
            }
            Err(e) => {
                warn!("{name}: {e}");
                (Drawn::Failed, None)
            }
        }
    }

    fn draw_copied(&mut self, state: &mut State, name: &str, node: DrmNode, crtc: crtc::Handle) -> (Drawn, Option<RenderElementStates>) {
        match self.try_draw_copied(state, name, node, crtc) {
            Ok(r) => r,
            Err(e) => {
                warn!("{name}, on the second graphics card: {e}");
                (Drawn::Failed, None)
            }
        }
    }

    fn try_draw_copied(
        &mut self,
        state: &mut State,
        name: &str,
        node: DrmNode,
        crtc: crtc::Handle,
    ) -> Result<(Drawn, Option<RenderElementStates>), Error> {
        let main = self.main;
        let [Some(from), Some(to)] = self.cards.get_disjoint_mut([&main, &node]) else { return Err("a card is missing".into()) };
        let out = to.outputs.get_mut(&crtc).ok_or("the screen is gone")?;
        let size = out.output.current_mode().ok_or("no resolution")?.size;
        let scale = out.output.current_scale().fractional_scale();
        if out.copy.as_ref().is_none_or(|c| c.size != size) {
            // A simple memory layout both cards understand.
            let mut allocator = GbmAllocator::new(from.gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::LINEAR);
            let buffer = allocator.create_buffer(size.w as u32, size.h as u32, Fourcc::Argb8888, &[Modifier::Linear])?.export()?;
            let texture = to.renderer.import_dmabuf(&buffer, None)?;
            let tracker = OutputDamageTracker::new(size, scale, Transform::Normal);
            out.copy = Some(Copy { buffer, texture, tracker, id: Id::new(), damage: DamageBag::default(), size });
        }
        let copy = out.copy.as_mut().ok_or("no buffer")?;
        let (elements, back) = state.scene(&mut from.renderer, name, For::Screen);
        if state.waits_for_first_picture() {
            return Ok((Drawn::Same, None));
        }
        let toned = state.toned(&mut from.renderer, name, &elements, back);
        let states = {
            let mut frame = from.renderer.bind(&mut copy.buffer)?;
            let (r, states) = match toned {
                Some((e, states)) => (copy.tracker.render_output(&mut from.renderer, &mut frame, 1, &e, back)?, Some(states)),
                None => (copy.tracker.render_output(&mut from.renderer, &mut frame, 1, &elements, back)?, None),
            };
            let states = states.unwrap_or(r.states);
            r.sync.wait()?;
            let Some(damage) = r.damage else { return Ok((Drawn::Same, Some(states))) };
            copy.damage.add(damage.iter().map(|d| smithay::utils::Rectangle::new((d.loc.x, d.loc.y).into(), (d.size.w, d.size.h).into())));
            states
        };
        let element: Copied = TextureRenderElement::from_texture_with_damage(
            copy.id.clone(),
            to.renderer.context_id(),
            (0.0, 0.0),
            copy.texture.clone(),
            1,
            Transform::Normal,
            None,
            None,
            None,
            None,
            copy.damage.snapshot(),
            Kind::Unspecified,
        );
        let elements = [element];
        let r = out.surface.render_frame(&mut to.renderer, &elements, Color32F::BLACK, FrameFlags::DEFAULT).map_err(|e| e.to_string())?;
        if r.is_empty {
            return Ok((Drawn::Same, Some(states)));
        }
        wait_until_drawn(&r);
        drop(r);
        let feedback = state.feedback(&out.output, &states);
        out.surface.queue_frame(Some(feedback))?;
        Ok((Drawn::Sent, Some(states)))
    }
}

/// Smithay shows one picture of its own when a screen is set up, and it is black if nobody says otherwise. This is
/// the colour the start animation has too, so nothing flashes before the desktop is drawn.
fn only_background(state: &State, crtc: crtc::Handle) -> DrmOutputRenderElements<GlesRenderer, crate::render::Elem> {
    let mut e = DrmOutputRenderElements::new();
    e.add_output(&crtc, state.background(), []);
    e
}

/// Most graphics cards are told to show a picture only when it is finished. Those that can't be told would
/// show it with holes, so here the desktop waits.
fn wait_until_drawn<B: Memory, F: Framebuffer, E>(r: &RenderFrameResult<'_, B, F, E>) {
    if r.needs_sync()
        && let PrimaryPlaneElement::Swapchain(e) = &r.primary_element
        && let Err(e) = e.sync.wait()
    {
        warn!("Waiting for the graphics card was broken off: {e:?}");
    }
}

/// A picture has reached the screen.
fn shown(state: &mut State, node: DrmNode, crtc: crtc::Handle, meta: Option<&DrmEventMetadata>) {
    let Backend::Screen(cards) = &mut state.backend else { return };
    let Some(out) = cards.cards.get_mut(&node).and_then(|c| c.outputs.get_mut(&crtc)) else { return };
    let name = out.name.clone();
    let time = meta.and_then(|m| match m.time {
        DrmEventTime::Monotonic(t) if !t.is_zero() => Some(t),
        _ => None,
    });
    let refresh =
        out.output.current_mode().map_or(Duration::from_millis(16), |m| Duration::from_secs_f64(1000.0 / f64::from(m.refresh.max(1))));
    match out.surface.frame_submitted() {
        Ok(Some(Some(mut feedback))) => {
            let flags = if time.is_some() { Presented::Vsync | Presented::HwClock | Presented::HwCompletion } else { Presented::Vsync };
            let at: smithay::utils::Time<smithay::utils::Monotonic> = time.unwrap_or_else(|| state.clock.now().into()).into();
            feedback.presented(at, Refresh::fixed(refresh), meta.map_or(0, |m| u64::from(m.sequence)), flags);
        }
        Ok(_) => {}
        Err(e) => warn!("{name}: {e}"),
    }
    state.frame_passed(&name);
}
