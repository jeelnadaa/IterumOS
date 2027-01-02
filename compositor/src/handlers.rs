// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens when programs talk to us over Wayland.

use std::sync::Arc;

use smithay::backend::renderer::buffer_has_alpha;
use smithay::backend::renderer::utils::{on_commit_buffer_handler, with_renderer_surface_state};
use smithay::delegate_dispatch2;
use smithay::desktop::{
    LayerSurface, PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, PopupUngrabStrategy, WindowSurfaceType,
    find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output,
};
use smithay::input::dnd::{DnDGrab, DndGrabHandler, DndTarget, GrabType, Source};
use smithay::input::keyboard::LedState;
use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData, Focus, PointerHandle};
use smithay::input::tablet::TabletSeatHandler;
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::Output;
use smithay::reexports::calloop::Interest;
use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as Decoration;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{ResizeEdge, State as Toplevel};
use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
    Mode as KdeMode, OrgKdeKwinServerDecoration,
};
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client as WaylandClient, Resource};
use smithay::utils::{Logical, Point, Rectangle, Serial};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    BufferAssignment, CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes, add_blocker, add_pre_commit_hook,
    get_parent, is_sync_subsurface, with_states,
};
use smithay::wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier, get_dmabuf};
use smithay::wayland::foreign_toplevel_list::{ForeignToplevelListHandler, ForeignToplevelListState};
use smithay::wayland::fractional_scale::{FractionalScaleHandler, with_fractional_scale};
use smithay::wayland::idle_inhibit::IdleInhibitHandler;
use smithay::wayland::idle_notify::{IdleNotifierHandler, IdleNotifierState};
use smithay::wayland::input_method::{InputMethodHandler, PopupSurface as InputPopup};
use smithay::wayland::keyboard_shortcuts_inhibit::{
    KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState, KeyboardShortcutsInhibitor,
};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::pointer_constraints::{ConstraintRemove, PointerConstraintsHandler, with_pointer_constraint};
use smithay::wayland::security_context::{SecurityContext, SecurityContextHandler, SecurityContextListenerSource};
use smithay::wayland::selection::data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus};
use smithay::wayland::selection::ext_data_control::{DataControlHandler as ExtDataControlHandler, DataControlState as ExtDataControlState};
use smithay::wayland::selection::primary_selection::{PrimarySelectionHandler, PrimarySelectionState, set_primary_focus};
use smithay::wayland::selection::wlr_data_control::{DataControlHandler, DataControlState};
use smithay::wayland::selection::{SelectionHandler, SelectionSource, SelectionTarget};
use smithay::wayland::session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker};
use smithay::wayland::shell::kde::decoration::{KdeDecorationHandler, KdeDecorationState};
use smithay::wayland::shell::wlr_layer::{
    ExclusiveZone, KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
    WlrLayerShellState,
};
use smithay::wayland::shell::xdg::decoration::XdgDecorationHandler;
use smithay::wayland::shell::xdg::{PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::text_input::TextInputActivation;
use smithay::wayland::virtual_keyboard::{VirtualKeyboardBackend, VirtualKeyboardHandler};
use smithay::wayland::xdg_activation::{XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData};
use smithay::wayland::xdg_foreign::{XdgForeignHandler, XdgForeignState};
use tracing::warn;

use crate::grabs::Edges;
use crate::state::{Client, State};
use crate::windows::Place;

delegate_dispatch2!(State);

pub fn has_picture(surface: &WlSurface) -> bool {
    with_renderer_surface_state(surface, |s| s.buffer().is_some()).unwrap_or(false)
}

/// Whether something behind the window can be seen through it. `window` is its part of the surface.
pub fn see_through(surface: &WlSurface, window: Rectangle<i32, Logical>) -> bool {
    with_renderer_surface_state(surface, |s| {
        let Some(b) = s.buffer() else { return false };
        if buffer_has_alpha(b) == Some(false) {
            return false;
        }
        let solid = s.opaque_regions().map(|r| r.iter().filter_map(|r| r.intersection(window)).collect::<Vec<_>>()).unwrap_or_default();
        !covers(&solid, window)
    })
    .unwrap_or(false)
}

/// Round corners are always a little see-through, so nearly everything is enough.
fn covers(solid: &[Rectangle<i32, Logical>], window: Rectangle<i32, Logical>) -> bool {
    let size = |r: &Rectangle<i32, Logical>| i64::from(r.size.w) * i64::from(r.size.h);
    solid.iter().map(size).sum::<i64>() * 100 >= size(&window) * 95
}

fn root_of(surface: &WlSurface) -> WlSurface {
    let mut root = surface.clone();
    while let Some(p) = get_parent(&root) {
        root = p;
    }
    root
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.proto.shm
    }
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.proto.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a WaylandClient) -> &'a CompositorClientState {
        &client.get_data::<Client>().expect("every client is added with this data").compositor
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        // Waits until the graphics card has finished drawing a picture before using it.
        add_pre_commit_hook::<Self, _>(surface, |state, _, surface| {
            let new = with_states(surface, |s| match s.cached_state.get::<SurfaceAttributes>().pending().buffer.as_ref() {
                Some(BufferAssignment::NewBuffer(b)) => (get_dmabuf(b).cloned().ok(), false),
                Some(BufferAssignment::Removed) => (None, true),
                None => (None, false),
            });
            if let (Some(dmabuf), _) = &new
                && let Ok((blocker, source)) = dmabuf.generate_blocker(Interest::READ)
                && let Some(client) = surface.client()
            {
                let added = state.handle.insert_source(source, move |_, _, state| {
                    let dh = state.dh.clone();
                    state.client_compositor_state(&client).blocker_cleared(state, &dh);
                    Ok(())
                });
                if added.is_ok() {
                    add_blocker(surface, blocker);
                }
            }
            if new.1 {
                state.panel_closes(surface);
            }
            if new.1
                && let Some(id) = state.win_of(surface).filter(|w| w.mapped).map(|w| w.id)
            {
                // The picture is about to go. Keep one for the closing animation.
                state.snapshot(id, iterum_components::Moment::WindowClose);
            }
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.backend_early_import(surface);
        self.popups.commit(surface);
        if is_sync_subsurface(surface) {
            return;
        }
        let root = root_of(surface);
        if let Some(id) = self.win_of(&root).map(|w| w.id) {
            self.window_commit(id, &root == surface);
        } else if let Some(popup) = self.popups.find_popup(surface) {
            if let PopupKind::Xdg(p) = &popup
                && !p.is_initial_configure_sent()
            {
                let _ = p.send_configure();
            }
            self.redraw_all();
        } else if self.layer_commit(&root) {
        } else if self.lock.surfaces.values().any(|s| *s.wl_surface() == root) {
            self.lock_commit();
        } else {
            self.icon_commit(surface);
        }
    }
}

impl State {
    fn window_commit(&mut self, id: u64, is_root: bool) {
        let Some(w) = self.win_mut(id) else { return };
        w.window.on_commit();
        if is_root {
            if !w.toplevel().is_initial_configure_sent() {
                self.first_configure(id);
                return;
            }
            let picture = has_picture(w.surface());
            if picture && !w.mapped {
                self.show_window(id);
                return;
            }
            if !picture && w.mapped {
                // Hidden by the program. It may show again later.
                w.mapped = false;
                self.untile(id);
                if self.active == Some(id) {
                    self.active = None;
                    match self.recent(&self.active_screen_name()) {
                        Some(n) => self.focus(n),
                        None => self.update_focus(),
                    }
                }
                self.arrange_all();
                self.dirty = true;
                self.redraw_all();
                return;
            }
            let size = w.window.geometry().size;
            let mut resized = false;
            if size != w.rect.size && size.w > 0 && size.h > 0 {
                let free = w.place == Place::Free && !w.fullscreen;
                if let Some(r) = w.resizing.as_mut().filter(|r| r.at == w.rect.loc) {
                    if r.left {
                        w.rect.loc.x = r.right_edge - size.w;
                    }
                    if r.top {
                        w.rect.loc.y = r.bottom_edge - size.h;
                    }
                    r.at = w.rect.loc;
                }
                if free {
                    w.rect.size = size;
                    resized = true;
                }
            }
            if let Some(last) = w.resizing.and_then(|r| r.last)
                && w.toplevel().with_cached_state(|s| s.last_acked.as_ref().is_some_and(|c| c.serial.is_no_older_than(&last)))
            {
                w.resizing = None;
            }
            self.dirty |= resized;
        }
        self.redraw_window(id);
    }

    fn layer_commit(&mut self, root: &WlSurface) -> bool {
        let Some(output) = self
            .screens
            .iter()
            .map(|s| s.output.clone())
            .find(|o| layer_map_for_output(o).layer_for_surface(root, WindowSurfaceType::TOPLEVEL).is_some())
        else {
            return false;
        };
        let name = output.name();
        let before = self.usable(&name);
        let (configured, layer) = {
            let mut map = layer_map_for_output(&output);
            let sent = with_states(root, |s| {
                s.data_map.get::<LayerSurfaceData>().is_some_and(|d| d.lock().expect("not poisoned").initial_configure_sent)
            });
            // First arrange, so the panel hears the right size at once.
            map.arrange();
            (sent, map.layer_for_surface(root, WindowSurfaceType::TOPLEVEL).cloned())
        };
        if let Some(l) = &layer {
            if !configured {
                l.layer_surface().send_configure();
            }
            self.focus_new_menu(l, root);
        }
        if self.usable(&name) != before {
            self.arrange_all();
            self.keep_windows_on_screens();
            self.dirty = true;
        }
        self.update_focus();
        if self.panel_focus.as_ref() == Some(root) {
            self.give_kept_keys();
        }
        self.redraw(&name);
        true
    }

    /// A menu that just opened gets the keyboard, so the user can type at once.
    /// Bars ask for the keyboard too, but they keep space for themselves and wait for a click.
    fn focus_new_menu(&mut self, l: &LayerSurface, root: &WlSurface) {
        struct Shown(std::cell::Cell<bool>);
        l.user_data().insert_if_missing(|| Shown(false.into()));
        let shown = has_picture(root);
        if l.user_data().get::<Shown>().is_some_and(|s| s.0.replace(shown) == shown) {
            return;
        }
        if shown {
            self.panel_opens(root);
        }
        let state = l.cached_state();
        let menu = state.keyboard_interactivity == KeyboardInteractivity::OnDemand
            && matches!(l.layer(), Layer::Top | Layer::Overlay)
            && !matches!(state.exclusive_zone, ExclusiveZone::Exclusive(_));
        if shown && menu {
            self.panel_focus = Some(root.clone());
        } else if !shown && self.panel_focus.as_ref() == Some(root) {
            self.panel_focus = None;
        }
    }

    fn lock_commit(&mut self) {
        // Only tell the program "locked" once nothing else can be seen.
        let ready = self.screens.iter().all(|s| self.lock.surfaces.get(&s.name).is_some_and(|l| has_picture(l.wl_surface())));
        if ready && self.lock.waiting.is_some() {
            self.lock.waiting_drawn = true;
        }
        self.update_focus();
        self.redraw_all();
    }

    fn icon_commit(&mut self, surface: &WlSurface) {
        let moved = || with_states(surface, |s| s.cached_state.get::<SurfaceAttributes>().current().buffer_delta.take());
        if matches!(&self.cursor, CursorImageStatus::Surface(s) if s == surface) {
            if let Some(d) = moved() {
                with_states(surface, |s| {
                    if let Some(c) = s.data_map.get::<CursorImageSurfaceData>() {
                        c.lock().expect("not poisoned").hotspot -= d;
                    }
                });
            }
            self.redraw_all();
        } else if self.dnd_icon.as_ref().is_some_and(|(s, _)| s == surface) {
            if let (Some(d), Some((_, at))) = (moved(), &mut self.dnd_icon) {
                *at += d;
            }
            self.redraw_all();
        }
    }

    /// Keeps a menu inside the screen.
    fn unconstrain(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else { return };
        let origin = get_popup_toplevel_coords(&kind);
        let area = if let Some(w) = self.win_of(&root) {
            let Some(s) = self.screen(&w.screen) else { return };
            Rectangle::new(s.rect.loc - w.rect.loc - origin, s.rect.size)
        } else {
            let hit = self.screens.iter().find_map(|s| {
                let map = layer_map_for_output(&s.output);
                let l = map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL)?;
                Some(Rectangle::new(Point::<i32, Logical>::from((0, 0)) - map.layer_geometry(l)?.loc - origin, s.rect.size))
            });
            let Some(a) = hit else { return };
            a
        };
        popup.with_pending_state(|s| s.geometry = s.positioner.get_unconstrained_geometry(area));
    }

    pub fn resize_lock_surfaces(&mut self) {
        self.lock.surfaces.retain(|name, _| self.screens.iter().any(|s| s.name == *name));
        for s in &self.screens {
            if let Some(l) = self.lock.surfaces.get(&s.name) {
                let size = (s.rect.size.w as u32, s.rect.size.h as u32);
                l.with_pending_state(|p| p.size = Some(size.into()));
                l.send_configure();
            }
        }
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.proto.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.open_window(surface);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.close_window(surface.wl_surface());
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_of(surface.wl_surface()).filter(|w| w.toplevel().is_initial_configure_sent()).map(|w| w.id) {
            self.read_names(id);
        }
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.title_changed(surface);
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        let parent = surface.parent().and_then(|p| self.win_of(&p)).map(|w| w.id);
        if let Some(id) = self.win_of(surface.wl_surface()).map(|w| w.id)
            && let Some(w) = self.win_mut(id)
        {
            w.parent = parent;
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, _: PositionerState) {
        self.unconstrain(&surface);
        if let Err(e) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            warn!("A menu couldn't open: {e}");
        }
    }

    fn popup_destroyed(&mut self, _: PopupSurface) {
        self.redraw_all();
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|s| {
            s.geometry = positioner.get_geometry();
            s.positioner = positioner;
        });
        self.unconstrain(&surface);
        surface.send_repositioned(token);
    }

    fn grab(&mut self, surface: PopupSurface, seat: WlSeat, serial: Serial) {
        // A menu behind everything opens without a grab: that would take the keyboard of the person.
        let Some(seat) = Seat::<Self>::from_resource(&seat).filter(|s| *s == self.seat) else { return };
        let kind = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&kind) else { return };
        let Ok(mut grab) = self.popups.grab_popup(root, kind, &seat, serial) else { return };
        if let Some(k) = seat.get_keyboard() {
            if k.is_grabbed() && !(k.has_grab(serial) || k.has_grab(grab.previous_serial().unwrap_or(serial))) {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            k.set_focus(self, grab.current_grab(), serial);
            k.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        if let Some(p) = seat.get_pointer() {
            if p.is_grabbed() && !(p.has_grab(serial) || p.has_grab(grab.previous_serial().unwrap_or_else(|| grab.serial()))) {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            p.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        }
        self.popup_grab = Some(grab);
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: WlSeat, _: Serial) {
        if !self.is_mine(&seat) {
            return;
        }
        if let Some(id) = self.win_of(surface.wl_surface()).map(|w| w.id) {
            self.start_move(id, true);
        }
    }

    fn resize_request(&mut self, surface: ToplevelSurface, seat: WlSeat, _: Serial, edges: ResizeEdge) {
        if !self.is_mine(&seat) {
            return;
        }
        use ResizeEdge as E;
        let e = Edges {
            left: matches!(edges, E::Left | E::TopLeft | E::BottomLeft),
            right: matches!(edges, E::Right | E::TopRight | E::BottomRight),
            top: matches!(edges, E::Top | E::TopLeft | E::TopRight),
            bottom: matches!(edges, E::Bottom | E::BottomLeft | E::BottomRight),
        };
        if let Some(id) = self.win_of(surface.wl_surface()).map(|w| w.id) {
            self.start_resize(id, e);
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.request(&surface, Toplevel::Maximized, true, |state, id| state.set_place(id, Place::Maximized));
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.request(&surface, Toplevel::Maximized, false, |state, id| {
            if state.win(id).is_some_and(|w| w.place == Place::Maximized) {
                state.toggle_maximize(id);
            }
        });
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, output: Option<WlOutput>) {
        let screen = output.and_then(|o| Output::from_resource(&o)).map(|o| o.name());
        self.request(&surface, Toplevel::Fullscreen, true, |state, id| state.set_fullscreen(id, true, screen));
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.request(&surface, Toplevel::Fullscreen, false, |state, id| state.set_fullscreen(id, false, None));
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_of(surface.wl_surface()).map(|w| w.id) {
            self.minimize(id);
        }
    }

    fn show_window_menu(&mut self, surface: ToplevelSurface, seat: WlSeat, _: Serial, _: Point<i32, Logical>) {
        if !self.is_mine(&seat) {
            return;
        }
        if let Some(id) = self.win_of(surface.wl_surface()).map(|w| w.id) {
            let d = crate::actions::Doing { window: Some(id), ..crate::actions::Doing::just(iterum_components::Action::WindowMenu, "") };
            self.act(&d);
        }
    }
}

impl State {
    /// Whether the person did it, and not the hands behind everything.
    fn is_mine(&self, seat: &WlSeat) -> bool {
        Seat::<Self>::from_resource(seat).is_some_and(|s| s == self.seat)
    }

    /// A program asks for a state. Before its first picture it is only noted.
    fn request(&mut self, surface: &ToplevelSurface, what: Toplevel, on: bool, f: impl FnOnce(&mut Self, u64)) {
        let Some(id) = self.win_of(surface.wl_surface()).map(|w| w.id) else { return };
        if surface.is_initial_configure_sent() {
            f(self, id);
            // The rules of Wayland demand an answer even when nothing changed.
            surface.send_configure();
        } else {
            surface.with_pending_state(|s| if on { s.states.set(what) } else { s.states.unset(what) });
        }
    }

    fn set_own_title(&mut self, surface: &WlSurface, own: bool) {
        let Some(w) = self.win_of(surface) else { return };
        let (id, tab) = (w.id, self.tab_height());
        let before = w.outer(tab);
        if let Some(w) = self.win_mut(id) {
            if w.own_title == own {
                return;
            }
            w.own_title = own;
        }
        self.restyle(id);
        if let Some(w) = self.win_mut(id).filter(|w| w.mapped && w.place == Place::Free) {
            // Keeps the top edge where it was.
            let now = w.outer(tab);
            w.rect.loc += before.loc - now.loc;
        }
        self.fit(id);
        self.redraw_all();
    }
}

impl XdgDecorationHandler for State {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        XdgDecorationHandler::request_mode(self, toplevel, Decoration::ServerSide);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: Decoration) {
        // Without title bars in the theme, a program must not add its own either.
        let ours = mode == Decoration::ServerSide || !self.set.title.enabled;
        toplevel.with_pending_state(|s| s.decoration_mode = Some(if ours { Decoration::ServerSide } else { Decoration::ClientSide }));
        self.set_own_title(toplevel.wl_surface(), !ours);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        XdgDecorationHandler::request_mode(self, toplevel, Decoration::ServerSide);
    }

    fn decoration_destroyed(&mut self, toplevel: ToplevelSurface) {
        self.set_own_title(toplevel.wl_surface(), true);
    }
}

impl KdeDecorationHandler for State {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.proto.kde_decoration
    }

    fn new_decoration(&mut self, surface: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        decoration.mode(KdeMode::Server);
        // Some programs ask before they open the window.
        self.no_own_title.retain(smithay::utils::IsAlive::alive);
        self.no_own_title.push(surface.clone());
        self.set_own_title(surface, false);
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: smithay::reexports::wayland_server::WEnum<KdeMode>,
    ) {
        let Ok(mode) = mode.into_result() else { return };
        let ours = mode == KdeMode::Server || (!self.set.title.enabled && mode == KdeMode::Client);
        decoration.mode(if ours { KdeMode::Server } else { mode });
        self.no_own_title.retain(|s| s != surface);
        if ours {
            self.no_own_title.push(surface.clone());
        }
        self.set_own_title(surface, !ours);
    }
}

impl WlrLayerShellHandler for State {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.proto.layer_shell
    }

    fn new_layer_surface(&mut self, surface: WlrLayerSurface, output: Option<WlOutput>, _: Layer, namespace: String) {
        let wanted = output.as_ref().and_then(Output::from_resource).filter(|o| self.screen_of(o).is_some());
        let active = self.active_screen_name();
        let Some(output) = wanted.or_else(|| self.screen(&active).map(|s| s.output.clone())) else {
            surface.send_close();
            return;
        };
        if let Err(e) = layer_map_for_output(&output).map_layer(&LayerSurface::new(surface, namespace)) {
            warn!("A panel couldn't open: {e}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        self.panel_closes(surface.wl_surface());
        for s in &self.screens {
            let mut map = layer_map_for_output(&s.output);
            let hit = map.layers().find(|l| l.layer_surface() == &surface).cloned();
            if let Some(l) = hit {
                map.unmap_layer(&l);
            }
        }
        if self.panel_focus.as_ref() == Some(surface.wl_surface()) {
            self.panel_focus = None;
        }
        self.arrange_all();
        self.update_focus();
        self.dirty = true;
        self.redraw_all();
    }

    fn new_popup(&mut self, _: WlrLayerSurface, popup: PopupSurface) {
        self.unconstrain(&popup);
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focus: Option<&WlSurface>) {
        let client = focus.and_then(|s| self.dh.get_client(s.id()).ok());
        set_data_device_focus(&self.dh, seat, client.clone());
        set_primary_focus(&self.dh, seat, client);
    }

    fn cursor_image(&mut self, seat: &Seat<Self>, image: CursorImageStatus) {
        // The hands behind everything have no pointer that anybody sees.
        if seat != &self.seat {
            return;
        }
        self.cursor = image;
        self.redraw_all();
    }

    fn led_state_changed(&mut self, seat: &Seat<Self>, leds: LedState) {
        if seat != &self.seat {
            return;
        }
        self.input.set_leds(leds);
    }
}

impl TabletSeatHandler for State {
    type ToolFocus = WlSurface;

    fn tablet_tool_image(&mut self, _: &smithay::backend::input::TabletToolDescriptor, image: CursorImageStatus) {
        self.cursor = image;
        self.redraw_all();
    }
}

impl SelectionHandler for State {
    type SelectionUserData = ();

    fn new_selection(&mut self, target: SelectionTarget, source: Option<SelectionSource>, _: Seat<Self>) {
        if target == SelectionTarget::Clipboard {
            // The shell remembers what was copied. It learns only the kinds here and asks for the content itself.
            self.ipc.tell_all(&iterum_ipc::Reply::Clipboard(source.map(|s| s.mime_types()).unwrap_or_default()));
        }
    }
}

impl DataDeviceHandler for State {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.proto.data_device
    }
}

impl WaylandDndGrabHandler for State {
    fn dnd_requested<S: Source>(&mut self, source: S, icon: Option<WlSurface>, seat: Seat<Self>, serial: Serial, kind: GrabType) {
        self.dnd_icon = icon.map(|s| (s, (0, 0).into()));
        match kind {
            GrabType::Pointer => {
                let Some(pointer) = seat.get_pointer() else { return };
                let Some(start) = pointer.grab_start_data() else { return };
                pointer.set_grab(self, DnDGrab::new_pointer(&self.dh, start, source, seat), serial, Focus::Keep);
            }
            GrabType::Touch => {
                let Some(touch) = seat.get_touch() else { return };
                let Some(start) = touch.grab_start_data() else { return };
                touch.set_grab(self, DnDGrab::new_touch(&self.dh, start, source, seat), serial);
            }
        }
    }
}

impl DndGrabHandler for State {
    fn dropped(&mut self, _: Option<DndTarget<'_, Self>>, _: bool, _: Seat<Self>, _: Point<f64, Logical>) {
        self.dnd_icon = None;
        self.redraw_all();
    }
}

impl PrimarySelectionHandler for State {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.proto.primary
    }
}

impl DataControlHandler for State {
    fn data_control_state(&mut self) -> &mut DataControlState {
        &mut self.proto.data_control
    }
}

impl ExtDataControlHandler for State {
    fn data_control_state(&mut self) -> &mut ExtDataControlState {
        &mut self.proto.ext_data_control
    }
}

impl OutputHandler for State {}
impl TextInputActivation for State {}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.proto.dmabuf
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: smithay::backend::allocator::dmabuf::Dmabuf, notifier: ImportNotifier) {
        if self.backend_import(&dmabuf) {
            let _ = notifier.successful::<Self>();
        } else {
            notifier.failed();
        }
    }
}

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let root = root_of(&surface);
        let screen = self.win_of(&root).map(|w| w.screen.clone()).unwrap_or_else(|| self.active_screen_name());
        if let Some(scale) = self.screen(&screen).map(crate::screens::Screen::scale) {
            with_states(&surface, |s| with_fractional_scale(s, |f| f.set_preferred_scale(scale)));
        }
    }
}

impl InputMethodHandler for State {
    fn new_popup(&mut self, surface: InputPopup) {
        if let Err(e) = self.popups.track_popup(PopupKind::from(surface)) {
            warn!("The typing suggestions couldn't open: {e}");
        }
    }
    fn popup_repositioned(&mut self, _: InputPopup) {
        self.redraw_all();
    }
    fn dismiss_popup(&mut self, surface: InputPopup) {
        if let Some(parent) = surface.get_parent().map(|p| p.surface.clone()) {
            let _ = PopupManager::dismiss_popup(&parent, &PopupKind::from(surface));
        }
        self.redraw_all();
    }
    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        self.win_of(parent).map(|w| w.window.geometry()).unwrap_or_default()
    }
}

impl smithay::wayland::virtual_pointer::VirtualPointerHandler for State {
    fn process_virtual_pointer_event(
        &mut self,
        event: smithay::backend::input::InputEvent<smithay::wayland::virtual_pointer::VirtualPointerBackend>,
    ) {
        use smithay::backend::input::{AbsolutePositionEvent, Event, InputEvent};
        if let InputEvent::PointerMotionAbsolute { event } = &event
            && let Some(r) = event.device().output().and_then(|o| self.screen_of(&o)).map(|s| s.rect)
        {
            self.activity();
            return self.point_at(event.position_transformed(r.size) + r.loc.to_f64(), event.time());
        }
        self.input_event(event);
    }
}

impl VirtualKeyboardHandler for State {
    fn process_virtual_keyboard_event(&mut self, event: smithay::backend::input::InputEvent<VirtualKeyboardBackend>) {
        self.virtual_key(event);
    }
}

impl KeyboardShortcutsInhibitHandler for State {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.proto.shortcuts_inhibit
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        let allowed = self.win_of(inhibitor.wl_surface()).is_none_or(|w| w.rule.allow_grabbing_keys != Some(false));
        if allowed {
            inhibitor.activate();
        }
    }
}

impl PointerConstraintsHandler for State {
    fn new_constraint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>) {
        if pointer.current_focus().as_ref() == Some(surface) {
            with_pointer_constraint(surface, pointer, |c| {
                if let Some(c) = c {
                    c.activate();
                }
            });
        }
    }

    fn remove_constraint(&mut self, _: &WlSurface, pointer: &PointerHandle<Self>, _: ConstraintRemove) {
        // A game tells where its own pointer was, so ours continues from there.
        if let Some((surface, at)) = self.input.pointer_hint.take()
            && let Some(w) = self.win_of(&surface)
        {
            pointer.set_location((w.rect.loc - w.window.geometry().loc).to_f64() + at);
            self.redraw_all();
        }
    }

    fn cursor_position_hint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>, location: Point<f64, Logical>) {
        if with_pointer_constraint(surface, pointer, |c| c.is_some_and(|c| c.is_active())) {
            self.input.pointer_hint = Some((surface.clone(), location));
        }
    }
}

impl XdgActivationHandler for State {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.proto.activation
    }

    fn token_created(&mut self, _: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        // Only a program the user is using right now may pass the focus on.
        let Some((serial, seat)) = data.serial else { return false };
        Seat::<Self>::from_resource(&seat).as_ref() == Some(&self.seat)
            && self
                .seat
                .get_keyboard()
                .and_then(|k| k.last_enter())
                .into_iter()
                .chain(self.pointer.last_enter())
                .any(|last| serial.is_no_older_than(&last))
    }

    fn request_activation(&mut self, _: XdgActivationToken, data: XdgActivationTokenData, surface: WlSurface) {
        let Some(w) = self.win_of(&surface) else { return };
        let (id, steal) = (w.id, w.rule.allow_focus_stealing.unwrap_or(self.set.windows.allow_focus_stealing));
        let fresh = data.timestamp.elapsed().as_secs() < 10;
        if steal || (fresh && data.serial.is_some()) {
            self.bring(id);
        } else if self.active != Some(id) {
            if let Some(w) = self.win_mut(id) {
                w.urgent = true;
            }
            self.dirty = true;
        }
    }
}

impl XdgForeignHandler for State {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.proto.foreign
    }
}

impl ForeignToplevelListHandler for State {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.proto.toplevels
    }
}

impl SecurityContextHandler for State {
    fn context_created(&mut self, source: SecurityContextListenerSource, context: SecurityContext) {
        let added = self.handle.insert_source(source, move |stream, (), state| {
            let data = Client { security: Some(context.clone()), ..Client::default() };
            if let Err(e) = state.dh.insert_client(stream, Arc::new(data)) {
                warn!("A sandboxed program couldn't connect: {e}");
            }
        });
        if added.is_err() {
            warn!("A sandbox couldn't be connected.");
        }
    }
}

impl IdleNotifierHandler for State {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        &mut self.proto.idle_notify
    }
}

impl IdleInhibitHandler for State {
    fn inhibit(&mut self, surface: WlSurface) {
        self.inhibitors.push(surface);
        self.check_idle();
    }
    fn uninhibit(&mut self, surface: WlSurface) {
        self.inhibitors.retain(|s| *s != surface);
        self.check_idle();
    }
}

impl State {
    /// A video only keeps the screen on while its window can be seen.
    pub fn check_idle(&mut self) {
        use smithay::utils::IsAlive;
        self.inhibitors.retain(IsAlive::alive);
        let by_program = self.inhibitors.iter().any(|s| self.win_of(&root_of(s)).is_none_or(|w| self.is_visible(w)));
        let by_rule = self.windows.iter().any(|w| w.rule.keep_awake == Some(true) && self.is_visible(w));
        let held = !self.lock.active && (by_program || by_rule);
        self.proto.idle_notify.set_is_inhibited(held);
        if self.idle.held && !held {
            // The time counts from the end of the video, not from its start.
            self.idle_reset();
        }
        self.idle.held = held;
    }
}

impl SessionLockHandler for State {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.proto.lock
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        // If the lock program crashed, a new one may take over. Dropping the request refuses it.
        let taken = self.lock.active && self.lock.surfaces.values().any(|s| smithay::utils::IsAlive::alive(s.wl_surface()));
        if taken {
            return;
        }
        self.lock.surfaces.clear();
        self.lock.waiting = Some(confirmation);
        self.lock.waiting_drawn = false;
        self.close_off();
        // A lock program that shows nothing must not keep the PC from locking.
        self.after(std::time::Duration::from_secs(2), |state| {
            state.lock.waiting_drawn = true;
            state.redraw_all();
        });
    }

    fn lock_destroyed(
        &mut self,
        _: &smithay::reexports::wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
    ) {
        // It gave up before the screen was locked.
        if self.lock.waiting.is_some() {
            self.unlock();
        }
    }

    fn unlock(&mut self) {
        self.lock.active = false;
        self.tell_locked();
        self.lock.since = None;
        self.lock.surfaces.clear();
        self.lock.waiting = None;
        self.update_focus();
        self.point_again();
        self.check_idle();
        self.dirty = true;
        self.redraw_all();
        self.happened(iterum_components::Event::Unlock, None);
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let Some(output) = Output::from_resource(&output) else { return };
        self.lock.surfaces.insert(output.name(), surface);
        self.resize_lock_surfaces();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_corners_alone_are_not_see_through() {
        let r = |x, y, w, h| Rectangle::new((x, y).into(), (w, h).into());
        let window = r(0, 0, 800, 600);
        assert!(covers(&[window], window));
        assert!(covers(&[r(0, 15, 800, 570), r(15, 0, 770, 15), r(15, 585, 770, 15)], window));
        assert!(!covers(&[], window));
        assert!(!covers(&[r(200, 0, 600, 600)], window), "a see-through side bar");
    }
}
