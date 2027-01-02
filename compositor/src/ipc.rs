// SPDX-License-Identifier: GPL-3.0-or-later
//! The socket other programs use: the shell, `iterumctl`, and scripts.

use std::cell::RefCell;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;

use iterum_ipc::{Desktop, Device, Panel, Reply, Request, Screen, State as Snapshot, Swipe, Window, socket_path};
use iterum_schema::Choice;
use smithay::desktop::layer_map_for_output;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction};
use tracing::warn;

use crate::actions::Doing;
use crate::state::State;
use crate::windows::Place;

/// A program that doesn't read its messages is dropped at this size.
const TOO_MUCH: usize = 4 * 1024 * 1024;

struct Peer {
    stream: UnixStream,
    unsent: Vec<u8>,
    subscribed: bool,
    /// Wants to know when the person takes the mouse.
    hand: bool,
    gone: bool,
}

impl Peer {
    fn send(&mut self, line: &[u8]) {
        self.unsent.extend_from_slice(line);
        self.flush();
    }

    fn flush(&mut self) {
        while !self.unsent.is_empty() {
            match self.stream.write(&self.unsent) {
                Ok(0) => self.gone = true,
                Ok(n) => drop(self.unsent.drain(..n)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => self.gone = true,
            }
            if self.gone {
                break;
            }
        }
        self.gone |= self.unsent.len() > TOO_MUCH;
    }
}

#[derive(Default)]
pub struct Ipc {
    peers: Vec<Rc<RefCell<Peer>>>,
    path: PathBuf,
    last: Option<Snapshot>,
}

impl Ipc {
    pub fn start(handle: &LoopHandle<'static, State>, display: &str) -> Self {
        let path = socket_path(display);
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) => {
                warn!("The control socket can't be made, so the shell won't work: {e}");
                return Self::default();
            }
        };
        // The folder is already private to the user. This is a second lock on the door.
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        let _ = listener.set_nonblocking(true);
        let added = handle.insert_source(Generic::new(listener, Interest::READ, Mode::Level), |_, listener, state: &mut State| {
            while let Ok((stream, _)) = listener.accept() {
                state.add_peer(stream);
            }
            Ok(PostAction::Continue)
        });
        if added.is_err() {
            warn!("The control socket isn't watched.");
        }
        Self { peers: vec![], path, last: None }
    }

    pub fn stop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }

    pub fn tell_all(&mut self, reply: &Reply) {
        let Ok(mut line) = serde_json::to_vec(reply) else { return };
        line.push(b'\n');
        for p in &self.peers {
            let mut p = p.borrow_mut();
            if p.subscribed {
                p.send(&line);
            }
        }
        self.peers.retain(|p| !p.borrow().gone);
    }

    /// Tells who asked for it, once.
    pub fn tell_hand(&mut self) {
        let Ok(mut line) = serde_json::to_vec(&Reply::Hand) else { return };
        line.push(b'\n');
        for p in &self.peers {
            let mut p = p.borrow_mut();
            if std::mem::take(&mut p.hand) {
                p.send(&line);
            }
        }
    }

    /// True when the shell or another program listens.
    pub fn has_listeners(&self) -> bool {
        self.peers.iter().any(|p| p.borrow().subscribed)
    }
}

impl State {
    fn add_peer(&mut self, stream: UnixStream) {
        let _ = stream.set_nonblocking(true);
        let Ok(copy) = stream.try_clone() else { return };
        let peer = Rc::new(RefCell::new(Peer { stream, unsent: vec![], subscribed: false, hand: false, gone: false }));
        self.ipc.peers.push(peer.clone());
        let mut received = Vec::new();
        let _ = self.handle.insert_source(Generic::new(copy, Interest::READ, Mode::Level), move |_, stream, state| {
            let mut buffer = [0; 4096];
            loop {
                // SAFETY: the stream is only read from here and never replaced.
                #[allow(unsafe_code)]
                let n = unsafe { stream.get_mut() }.read(&mut buffer);
                match n {
                    Ok(0) => {
                        state.ipc.peers.retain(|p| !Rc::ptr_eq(p, &peer));
                        return Ok(PostAction::Remove);
                    }
                    Ok(n) => received.extend_from_slice(&buffer[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => {
                        state.ipc.peers.retain(|p| !Rc::ptr_eq(p, &peer));
                        return Ok(PostAction::Remove);
                    }
                }
            }
            while let Some(end) = received.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = received.drain(..=end).collect();
                let reply = match serde_json::from_slice::<Request>(&line) {
                    Ok(Request::Subscribe) => {
                        peer.borrow_mut().subscribed = true;
                        Reply::State(state.snapshot_state())
                    }
                    Ok(Request::Hand { watch, only_esc }) => {
                        peer.borrow_mut().hand = watch;
                        state.input.hand = watch.then_some(if only_esc { f64::NEG_INFINITY } else { 0.0 });
                        Reply::Ok
                    }
                    Ok(r) => state.answer(r),
                    Err(e) => Reply::Error(format!("This message can't be understood: {e}")),
                };
                if let Ok(mut line) = serde_json::to_vec(&reply) {
                    line.push(b'\n');
                    peer.borrow_mut().send(&line);
                }
            }
            if received.len() > TOO_MUCH || peer.borrow().gone {
                state.ipc.peers.retain(|p| !Rc::ptr_eq(p, &peer));
                return Ok(PostAction::Remove);
            }
            Ok(PostAction::Continue)
        });
    }

    fn answer(&mut self, request: Request) -> Reply {
        match request {
            Request::State => {
                let p = self.pointer.current_location().to_i32_round::<i32>();
                Reply::State(Snapshot { pointer: Some((p.x, p.y)), held: !self.input.buttons.is_empty(), ..self.snapshot_state() })
            }
            Request::Subscribe => Reply::State(self.snapshot_state()),
            Request::Do(d) => match Doing::parse(&d) {
                Ok(d) if d.window.is_some_and(|id| self.win(id).is_none()) => {
                    Reply::Error(format!("There is no window {}.", d.window.unwrap_or(0)))
                }
                Ok(d) => {
                    self.act(&d);
                    Reply::Ok
                }
                Err(e) => Reply::Error(e),
            },
            Request::Devices => Reply::Devices(
                self.input
                    .devices
                    .iter()
                    .map(|d| {
                        use smithay::reexports::input::DeviceCapability as C;
                        let kinds = [
                            (C::Keyboard, "keyboard"),
                            (C::Pointer, "pointer"),
                            (C::Touch, "touch"),
                            (C::TabletTool, "pen"),
                            (C::Gesture, "gestures"),
                            (C::Switch, "switch"),
                        ];
                        Device {
                            name: d.name().into(),
                            ago: self.input.own.ago(&d.name()),
                            kinds: kinds.iter().filter(|(c, _)| d.has_capability(*c)).map(|(_, n)| (*n).into()).collect(),
                        }
                    })
                    .chain(self.nested_device())
                    .collect(),
            ),
            Request::Speed => Reply::Speed(iterum_ipc::Speed { effects: self.effects().as_str().into(), ..self.speeds.take() }),
            Request::Measure { ms } => {
                self.drawing.measure_until = Some(self.now() + std::time::Duration::from_millis(u64::from(ms.min(3000))));
                let _ = self.speeds.take();
                self.redraw_all();
                Reply::Ok
            }
            Request::Panels => {
                let keys = self.seat.get_keyboard().and_then(|k| k.current_focus());
                Reply::Panels(
                    self.screens
                        .iter()
                        .flat_map(|s| {
                            let map = layer_map_for_output(&s.output);
                            let all: Vec<Panel> = map
                                .layers()
                                // One that asked for its place but hasn't drawn anything isn't there yet.
                                .filter(|l| crate::handlers::has_picture(l.wl_surface()))
                                .filter_map(|l| {
                                    let g = map.layer_geometry(l)?;
                                    Some(Panel {
                                        name: l.namespace().into(),
                                        screen: s.name.clone(),
                                        layer: format!("{:?}", l.layer()).to_lowercase(),
                                        x: g.loc.x + s.rect.loc.x,
                                        y: g.loc.y + s.rect.loc.y,
                                        width: g.size.w,
                                        height: g.size.h,
                                        keyboard: keys.as_ref() == Some(l.wl_surface()),
                                    })
                                })
                                .collect();
                            all
                        })
                        .collect(),
                )
            }
            Request::Capture { target, max_width, max_height, path } => match self.capture_to_file(&target, max_width, max_height, &path) {
                Ok((width, height)) => Reply::Picture { width, height },
                Err(e) => Reply::Error(e),
            },
            Request::Icon { app, screen, x, y, width, height } => {
                self.icons.insert((app, screen), crate::geometry::rect(x, y, width.max(1), height.max(1)));
                Reply::Ok
            }
            Request::Switcher { select, done } => {
                if let Some(id) = select {
                    self.select_in_switcher(id);
                }
                if done {
                    self.finish_switch(true);
                }
                Reply::Ok
            }
            Request::Spread { windows, dim, blur } => {
                self.spread_windows(windows, dim, blur);
                Reply::Ok
            }
            Request::Press { keys } => {
                self.press_keys(&keys);
                Reply::Ok
            }
            Request::Pointer { window, x, y, what } => match self.point_in(window, (x, y).into(), what) {
                Ok(()) => Reply::Ok,
                Err(e) => Reply::Error(e.into()),
            },
            // Belongs to a connection, and is answered where that is known.
            Request::Hand { .. } => Reply::Ok,

            Request::Behind { app, desktop } => {
                self.expect_behind(app, desktop);
                Reply::Ok
            }
            Request::Keys { window, keys } => match self.keys_behind(window, &keys) {
                Ok(()) => Reply::Ok,
                Err(e) => Reply::Error(e.into()),
            },
            Request::Swipe(s) => {
                match s {
                    Swipe::Begin { fingers } => self.swipe_begins(fingers),
                    Swipe::Move { x, y } => self.swipe_on(x, y),
                    Swipe::End => self.gesture_done(false),
                    Swipe::Cancel => self.gesture_done(true),
                }
                Reply::Ok
            }
            Request::Under { x, y } => {
                let p = (x, y).into();
                let what = if self.lock.active {
                    "lock screen".into()
                } else if let Some((id, part)) = self.frame_under(p) {
                    format!("frame {id} {part:?}")
                } else if let Some((s, _)) = self.surface_under(p) {
                    let panel = self.screens.iter().find_map(|sc| {
                        layer_map_for_output(&sc.output)
                            .layer_for_surface(&s, smithay::desktop::WindowSurfaceType::ALL)
                            .map(|l| format!("panel {}", l.namespace()))
                    });
                    panel.or_else(|| self.window_at(p).map(|id| format!("window {id}"))).unwrap_or_else(|| "surface".into())
                } else {
                    "nothing".into()
                };
                Reply::Under { what }
            }
        }
    }

    pub fn send_state(&mut self) {
        if !self.ipc.has_listeners() {
            return;
        }
        let now = self.snapshot_state();
        if self.ipc.last.as_ref() != Some(&now) {
            self.ipc.tell_all(&Reply::State(now.clone()));
            self.ipc.last = Some(now);
        }
    }

    pub fn snapshot_state(&self) -> Snapshot {
        let tab = self.tab_height();
        let windows = self
            .windows
            .iter()
            .filter(|w| w.mapped)
            .map(|w| {
                let o = w.outer(tab);
                Window {
                    id: w.id,
                    app: w.app.clone(),
                    title: w.title.clone(),
                    pid: w.pid,
                    desktop: w.desktop,
                    hidden_desktop: w.hidden.clone(),
                    screen: w.screen.clone(),
                    x: o.loc.x,
                    y: o.loc.y,
                    width: o.size.w,
                    height: o.size.h,
                    behind: w.behind,
                    content: (w.rect.loc.x - o.loc.x, w.rect.loc.y - o.loc.y),
                    visible: self.is_visible(w),
                    minimized: w.minimized,
                    maximized: w.place == Place::Maximized,
                    fullscreen: w.fullscreen,
                    floating: !w.tiled(),
                    snapped: matches!(w.place, Place::Snapped(_)),
                    always_on_top: w.on_top,
                    all_desktops: w.everywhere,
                    urgent: w.urgent,
                    x11: w.x11,
                    tag: w.tag.clone(),
                    tabs: w.tabs,
                    used: w.used,
                }
            })
            .collect();
        let active = self.active_screen_name();
        let main = self.main_screen_name();
        let mode = |m: &smithay::output::Mode| format!("{}x{}@{}", m.size.w, m.size.h, f64::from(m.refresh) / 1000.0);
        let screens_off = self
            .screens_off
            .iter()
            .map(|o| Screen {
                name: o.name(),
                description: crate::screens::description(o),
                modes: o.modes().iter().map(mode).collect(),
                width: o.current_mode().map_or(0, |m| m.size.w),
                height: o.current_mode().map_or(0, |m| m.size.h),
                ..Screen::default()
            })
            .collect();
        let screens = self
            .screens
            .iter()
            .map(|s| {
                let u = self.usable(&s.name);
                Screen {
                    name: s.name.clone(),
                    description: s.description(),
                    x: s.rect.loc.x,
                    y: s.rect.loc.y,
                    width: s.rect.size.w,
                    height: s.rect.size.h,
                    scale: s.scale(),
                    refresh: s.output.current_mode().map_or(0.0, |m| f64::from(m.refresh) / 1000.0),
                    modes: s.output.modes().iter().map(mode).collect(),
                    usable: (u.loc.x, u.loc.y, u.size.w, u.size.h),
                    desktop: s.desktop,
                    hidden_desktop: s.hidden.clone(),
                    focused: s.name == active,
                    main: s.name == main,
                }
            })
            .collect();
        let desktops = (1..=self.desktop_count)
            .map(|n| Desktop {
                number: n,
                name: self.desktop_name(n),
                layout: self.arrangement_kind(n, false).as_str().into(),
                shown_on: self.screens.iter().filter(|s| s.desktop == n).map(|s| s.name.clone()).collect(),
                windows: self.windows.iter().filter(|w| w.mapped && w.desktop == n && w.hidden.is_none()).count(),
            })
            .collect();
        let (keyboard_layouts, keyboard_layout) = self.layouts();
        Snapshot {
            windows,
            focused: self.active,
            screens,
            screens_off,
            desktops,
            locked: self.lock.active,
            mode: self.binds.mode.clone(),
            keyboard_layouts,
            keyboard_layout,
            pointer: None,
            held: false,
        }
    }
}
