// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything the compositor knows.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use iterum_components::{
    Animations, Automation, DesktopFrame, Desktops, Devices, Dwindle, Edge, Event, Gestures, HotCorners, Keyboard, Master, Mouse, Pointer,
    Power, Rules, Screens, Scrolling, Shortcuts, Snapping, Switcher, Tabs, Theme, Tiling, TitleBar, Touchpad, Wallpaper, Windows,
    palette::{self, Palette},
};
use iterum_config::Config;
use smithay::desktop::PopupManager;
use smithay::input::keyboard::XkbConfig;
use smithay::input::keyboard::repeat::KeyRepeat;
use smithay::input::pointer::{CursorIcon, CursorImageStatus, PointerHandle};
use smithay::input::{Seat, SeatState};
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, RegistrationToken};
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Display, DisplayHandle};
use smithay::utils::{Clock, Logical, Monotonic, Point};
use smithay::wayland::compositor::{CompositorClientState, CompositorState};
use smithay::wayland::cursor_shape::CursorShapeManagerState;
use smithay::wayland::dmabuf::DmabufState;
use smithay::wayland::fifo::FifoManagerState;
use smithay::wayland::foreign_toplevel_list::ForeignToplevelListState;
use smithay::wayland::fractional_scale::FractionalScaleManagerState;
use smithay::wayland::idle_inhibit::IdleInhibitManagerState;
use smithay::wayland::idle_notify::IdleNotifierState;
use smithay::wayland::image_capture_source::{ImageCaptureSourceState, OutputCaptureSourceState, ToplevelCaptureSourceState};
use smithay::wayland::image_copy_capture::ImageCopyCaptureState;
use smithay::wayland::input_method::InputMethodManagerState;
use smithay::wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitState;
use smithay::wayland::output::OutputManagerState;
use smithay::wayland::pointer_constraints::PointerConstraintsState;
use smithay::wayland::pointer_gestures::PointerGesturesState;
use smithay::wayland::presentation::PresentationState;
use smithay::wayland::relative_pointer::RelativePointerManagerState;
use smithay::wayland::security_context::{SecurityContext, SecurityContextState};
use smithay::wayland::selection::data_device::DataDeviceState;
use smithay::wayland::selection::ext_data_control::DataControlState as ExtDataControlState;
use smithay::wayland::selection::primary_selection::PrimarySelectionState;
use smithay::wayland::selection::wlr_data_control::DataControlState;
use smithay::wayland::session_lock::SessionLockManagerState;
use smithay::wayland::shell::kde::decoration::KdeDecorationState;
use smithay::wayland::shell::wlr_layer::WlrLayerShellState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::wayland::shell::xdg::decoration::XdgDecorationState;
use smithay::wayland::shm::ShmState;
use smithay::wayland::single_pixel_buffer::SinglePixelBufferState;
use smithay::wayland::socket::ListeningSocketSource;
use smithay::wayland::tablet_manager::TabletManagerState;
use smithay::wayland::text_input::TextInputManagerState;
use smithay::wayland::viewporter::ViewporterState;
use smithay::wayland::virtual_keyboard::VirtualKeyboardManagerState;
use smithay::wayland::xdg_activation::XdgActivationState;
use smithay::wayland::xdg_foreign::XdgForeignState;
use tracing::{error, info, warn};

use crate::backend::Backend;
use crate::binds::Binds;
use crate::capture::Captures;
use crate::ipc::Ipc;
use crate::layout;
use crate::render::Drawing;
use crate::screens::Screen;
use crate::windows::Win;
use crate::x11::X11;

/// The user's settings, read once and kept as plain values.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub theme: Theme,
    pub windows: Windows,
    pub glass_look: iterum_components::Glass,
    pub title: TitleBar,
    pub snapping: Snapping,
    pub desktops: Desktops,
    pub tiling: Tiling,
    pub layout: layout::Settings,
    pub tabs: Tabs,
    pub animations: Animations,
    pub rules: Rules,
    pub gestures: Gestures,
    pub corners: HotCorners,
    pub keyboard: Keyboard,
    pub mouse: Mouse,
    pub touchpad: Touchpad,
    pub devices: Devices,
    pub pointer: Pointer,
    pub screens: Screens,
    pub power: Power,
    pub automation: Automation,
    pub proxy: iterum_components::Proxy,
    /// Whether fcitx helps with typing.
    pub typing: bool,
    pub switcher: Switcher,
    pub wallpaper: Wallpaper,
    pub frame: DesktopFrame,
    /// The edge the menus belong to.
    pub bar: Option<Edge>,
    /// Empty space around the taskbar that belongs to it.
    pub bar_margin: i32,
    /// Not a setting: worked out from the time and the wallpaper.
    pub dark: bool,
    pub palette: Palette,
    /// The colours of the whole screen, for this minute.
    pub tone: Option<iterum_components::Tone>,
    /// The window frames of programs with a look of their own (SPEC section 6.2).
    pub apps: Vec<(String, AppFrame)>,
}

/// What the frame of one program's windows is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct AppFrame {
    pub windows: Windows,
    pub glass: iterum_components::Glass,
    pub title: TitleBar,
    pub dark: bool,
}

/// Whether a program that starts now hears of text that is only selected, and can paste it with the middle button.
pub static MIDDLE_PASTES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What a small copy of the user's own picture looks like. Known once its file has been read.
static PICTURE: std::sync::Mutex<Option<(std::path::PathBuf, Vec<[u8; 3]>)>> = std::sync::Mutex::new(None);

fn dark(scheme: iterum_components::Scheme) -> bool {
    use iterum_components::Scheme;
    match scheme {
        Scheme::Dark => true,
        Scheme::Light => false,
        Scheme::Auto => !(7..19).contains(&crate::render::local_hour()),
    }
}

impl Settings {
    /// Windows and panels let the wallpaper shine through softly.
    pub fn glass(&self) -> bool {
        self.theme.material == iterum_components::Material::Glass && !self.theme.high_contrast && self.windows.blur
    }

    pub fn read(c: &Config) -> Self {
        let mut windows: Windows = c.get();
        let (theme, wallpaper): (iterum_components::Theme, Wallpaper) = (c.get(), c.get());
        let dark = dark(theme.scheme);
        let palette =
            palette::palette(&wallpaper, dark, |file| PICTURE.lock().ok()?.as_ref().filter(|(f, _)| f == file).map(|(_, p)| p.clone()));
        let theme = theme.with(&palette);
        let mut rules: Rules = c.get();
        rules.windows.extend(
            c.css_window_rules().iter().map(|t| <iterum_components::WindowRule as iterum_schema::Component>::from_values(&t.values)),
        );
        for (name, blur) in c.css_panels() {
            rules.panels.push(iterum_components::PanelRule { name: name.clone(), blur: Some(*blur), ..Default::default() });
        }
        let borders = rules.windows.iter_mut().flat_map(|r| [&mut r.border_active, &mut r.border_inactive]).flatten();
        for g in borders.chain([&mut windows.border_active, &mut windows.border_inactive]) {
            for c in g.colors.iter_mut().filter(|c| *c == palette::ACCENT) {
                c.clone_from(&theme.accent);
            }
        }
        let tiling: Tiling = c.get();
        Self {
            layout: layout::Settings {
                gap_inner: windows.gap_inner as i32,
                gap_outer: windows.gap_outer as i32,
                smart_gaps: windows.smart_gaps,
                single_aspect: tiling.single_aspect,
                dwindle: c.get::<Dwindle>(),
                master: c.get::<Master>(),
                scrolling: c.get::<Scrolling>(),
            },
            theme,
            windows,
            glass_look: c.get(),
            title: c.get(),
            tone: c.get::<iterum_components::ScreenColors>().tone(crate::render::local_minute()),
            snapping: c.get(),
            desktops: c.get(),
            tiling,
            tabs: c.get(),
            animations: c.get(),
            rules,
            gestures: c.get(),
            corners: c.get(),
            keyboard: c.get(),
            mouse: c.get(),
            touchpad: c.get(),
            devices: c.get(),
            pointer: c.get(),
            screens: c.get(),
            power: c.get(),
            automation: c.get(),
            proxy: c.get(),
            typing: !c.get::<iterum_components::Typing>().languages.is_empty(),
            switcher: c.get(),
            wallpaper,
            frame: c.get(),
            bar_margin: c.get::<iterum_components::Taskbar>().margin as i32,
            bar: Some(c.get::<iterum_components::Taskbar>()).filter(|t| t.enabled).map(|t| t.position),
            dark,
            palette,
            apps: Self::read_apps(c),
        }
    }

    fn read_apps(c: &Config) -> Vec<(String, AppFrame)> {
        c.apps()
            .into_iter()
            .map(|a| {
                let own = Config::load_for(c.paths().clone(), c.components().to_vec(), Some(&a));
                let (mut windows, theme): (Windows, iterum_components::Theme) = (own.get(), own.get());
                let dark = dark(theme.scheme);
                let palette = palette::palette(&own.get(), dark, |file| {
                    PICTURE.lock().ok()?.as_ref().filter(|(f, _)| f == file).map(|(_, p)| p.clone())
                });
                let accent = theme.with(&palette).accent;
                for g in [&mut windows.border_active, &mut windows.border_inactive] {
                    g.colors.iter_mut().filter(|c| *c == palette::ACCENT).for_each(|c| c.clone_from(&accent));
                }
                (a, AppFrame { windows, glass: own.get(), title: own.get(), dark })
            })
            .collect()
    }

    /// The frame of a program, when it isn't the usual one. Windows and menus don't always write a name the same.
    pub fn frame_of(&self, app: &str) -> Option<&AppFrame> {
        let exact = self.apps.iter().find(|(a, _)| a.eq_ignore_ascii_case(app));
        // In CSS `app.firefox` is enough.
        exact.or_else(|| self.apps.iter().find(|(a, _)| iterum_css::settings::is_program(a, app))).map(|(_, f)| f)
    }

    pub fn glass_of(&self, app: &str) -> &iterum_components::Glass {
        self.frame_of(app).map_or(&self.glass_look, |f| &f.glass)
    }

    pub fn windows_of(&self, app: &str) -> &Windows {
        self.frame_of(app).map_or(&self.windows, |f| &f.windows)
    }

    pub fn title_of(&self, app: &str) -> &TitleBar {
        self.frame_of(app).map_or(&self.title, |f| &f.title)
    }
}

/// Wayland protocols. Most only need to be kept alive.
#[allow(dead_code)]
pub struct Protocols {
    pub compositor: CompositorState,
    pub data_device: DataDeviceState,
    pub primary: PrimarySelectionState,
    pub data_control: DataControlState,
    pub ext_data_control: ExtDataControlState,
    pub layer_shell: WlrLayerShellState,
    pub xdg_shell: XdgShellState,
    pub decoration: XdgDecorationState,
    pub kde_decoration: KdeDecorationState,
    pub activation: XdgActivationState,
    pub foreign: XdgForeignState,
    pub toplevels: ForeignToplevelListState,
    pub shm: ShmState,
    pub dmabuf: DmabufState,
    pub output: OutputManagerState,
    pub viewporter: ViewporterState,
    pub presentation: PresentationState,
    pub fractional: FractionalScaleManagerState,
    pub single_pixel: SinglePixelBufferState,
    pub fifo: FifoManagerState,
    pub shortcuts_inhibit: KeyboardShortcutsInhibitState,
    pub lock: SessionLockManagerState,
    pub idle_notify: IdleNotifierState<State>,
    pub idle_inhibit: IdleInhibitManagerState,
    pub capture_source: ImageCaptureSourceState,
    pub output_capture: OutputCaptureSourceState,
    pub toplevel_capture: ToplevelCaptureSourceState,
    pub copy_capture: ImageCopyCaptureState,
}

#[derive(Debug, Default)]
pub struct Client {
    pub compositor: CompositorClientState,
    pub security: Option<SecurityContext>,
}

impl ClientData for Client {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {
        SOMEBODY_LEFT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A program closed since we last looked. It may have taken the clipboard with it.
static SOMEBODY_LEFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The lock screen.
#[derive(Default)]
pub struct Lock {
    /// Nothing but the lock surfaces is drawn or gets input.
    pub active: bool,
    pub surfaces: HashMap<String, smithay::wayland::session_lock::LockSurface>,
    pub waiting: Option<smithay::wayland::session_lock::SessionLocker>,
    /// The lock screen has a picture on every screen.
    pub waiting_drawn: bool,
    /// When everything was closed off. The last picture stays for a moment, so that the screen doesn't
    /// flash black before the lock screen is there. Nothing in it can be used any more.
    pub since: Option<std::time::Duration>,
}

pub struct State {
    pub running: bool,
    /// A screen has shown a picture.
    pub seen: bool,
    /// It ends because it can't go on, not because somebody wants it.
    pub failed: bool,
    pub handle: LoopHandle<'static, State>,
    pub dh: DisplayHandle,
    pub socket: String,
    pub clock: Clock<Monotonic>,
    pub backend: Backend,
    pub proto: Protocols,
    pub seats: SeatState<State>,
    pub seat: Seat<State>,
    pub pointer: PointerHandle<State>,
    pub behind: crate::behind::Behind,
    pub popups: PopupManager,
    /// The menu that has the pointer and the keyboard for itself.
    pub popup_grab: Option<smithay::desktop::PopupGrab<Self>>,

    pub config: Config,
    pub set: Settings,
    pub binds: Binds,

    pub screens: Vec<Screen>,
    /// Connected, but switched off in the settings.
    pub screens_off: Vec<smithay::output::Output>,
    /// From the lowest to the one in front.
    pub windows: Vec<Win>,
    pub next_id: u64,
    /// The window being used. It stays this while a menu has the keyboard.
    pub active: Option<u64>,
    /// A panel the user clicked that wants the keyboard.
    pub panel_focus: Option<WlSurface>,
    pub tab_sets: crate::windows::TabSets,
    /// Counts up each time a window gets the focus.
    pub used: u64,
    pub arrangements: HashMap<(u32, String), layout::Arrangement>,
    /// The desktops that exist, from 1.
    pub desktop_count: u32,
    pub last_desktop: u32,
    /// Windows minimized by "show desktop", to bring back.
    pub shown_desktop: Vec<u64>,
    /// Where each program's button is, by program and screen.
    pub icons: HashMap<(String, String), crate::geometry::Rect>,
    pub switcher: Option<crate::actions::Switching>,

    pub cursor: CursorImageStatus,
    /// The compositor's own pointer picture, such as the arrows at a window's edge.
    pub own_cursor: Option<CursorIcon>,
    pub cursor_hidden: bool,
    pub cursor_moved: Duration,
    /// Somebody already looks whether the pointer rests.
    pub cursor_watched: bool,
    pub dnd_icon: Option<(WlSurface, Point<i32, Logical>)>,
    pub repeat: KeyRepeat<State>,
    pub bind_repeat: Option<RegistrationToken>,
    pub input: crate::input::Input,
    pub idle: crate::idle::Idle,
    /// This is only a login screen: when its program ends, so do we.
    pub end_with_shell: bool,
    /// Which of the keyboard layouts is in use, from 0.
    pub input_layout: usize,
    pub lock: Lock,
    pub inhibitors: Vec<WlSurface>,
    /// Programs that asked us to draw their title bar.
    pub no_own_title: Vec<WlSurface>,
    pub zoom: f64,
    /// The overview is open, or closing.
    pub spread: Option<crate::render::Spread>,

    pub drawing: Drawing,
    pub speeds: crate::speed::Speeds,
    pub reader: crate::reader::Reader,
    /// How much decoration this PC can do.
    pub fit: crate::fit::Fit,
    pub ipc: Ipc,
    pub captures: Captures,
    pub x11: Option<X11>,
    /// Gives controllers their changed buttons, while there are any.
    pads: Option<std::process::Child>,
    /// The focus or the windows changed, so others need to hear about it.
    pub dirty: bool,
}

impl State {
    pub fn new(events: &EventLoop<'static, Self>, display: Display<Self>) -> Self {
        let dh = display.handle();
        let handle = events.handle();
        let clock = Clock::new();

        let source = ListeningSocketSource::new_auto().expect("XDG_RUNTIME_DIR is set and can be written to");
        let socket = source.socket_name().to_string_lossy().into_owned();
        handle
            .insert_source(source, |stream, (), state| {
                if let Err(e) = state.dh.insert_client(stream, Arc::new(Client::default())) {
                    warn!("A program couldn't connect: {e}");
                }
            })
            .expect("the event loop accepts sources");
        handle
            .insert_source(Generic::new(display, Interest::READ, Mode::Level), |_, display, state| {
                // SAFETY: the display stays in this source and is never dropped or replaced.
                #[allow(unsafe_code)]
                let result = unsafe { display.get_mut() }.dispatch_clients(state);
                if let Err(e) = result {
                    error!("Wayland: {e}");
                }
                Ok(PostAction::Continue)
            })
            .expect("the event loop accepts sources");

        let (config, watcher) = iterum_components::load_watched(None);
        let set = Settings::read(&config);
        for p in config.problems() {
            warn!("{p}");
        }

        let primary = PrimarySelectionState::new_with_filter::<Self, _>(&dh, |_| MIDDLE_PASTES.load(std::sync::atomic::Ordering::Relaxed));
        // Clipboard managers see everything copied, so sandboxed programs can't be one.
        let trusted = |c: &smithay::reexports::wayland_server::Client| c.get_data::<Client>().is_none_or(|c| c.security.is_none());
        let server_side =
            smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode::Server;
        let proto = Protocols {
            compositor: CompositorState::new::<Self>(&dh),
            data_device: DataDeviceState::new::<Self>(&dh),
            data_control: DataControlState::new::<Self, _>(&dh, Some(&primary), trusted),
            ext_data_control: ExtDataControlState::new::<Self, _>(&dh, Some(&primary), trusted),
            primary,
            layer_shell: WlrLayerShellState::new_with_filter::<Self, _>(&dh, trusted),
            xdg_shell: XdgShellState::new::<Self>(&dh),
            decoration: XdgDecorationState::new::<Self>(&dh),
            kde_decoration: KdeDecorationState::new::<Self>(&dh, server_side),
            activation: XdgActivationState::new::<Self>(&dh),
            foreign: XdgForeignState::new::<Self>(&dh),
            toplevels: ForeignToplevelListState::new_with_filter::<Self>(&dh, trusted),
            shm: ShmState::new::<Self>(&dh, vec![]),
            dmabuf: DmabufState::new(),
            output: OutputManagerState::new_with_xdg_output::<Self>(&dh),
            viewporter: ViewporterState::new::<Self>(&dh),
            presentation: PresentationState::new::<Self>(&dh, clock.id() as u32),
            fractional: FractionalScaleManagerState::new::<Self>(&dh),
            single_pixel: SinglePixelBufferState::new::<Self>(&dh),
            fifo: FifoManagerState::new::<Self>(&dh),
            shortcuts_inhibit: KeyboardShortcutsInhibitState::new::<Self>(&dh),
            lock: SessionLockManagerState::new::<Self, _>(&dh, trusted),
            idle_notify: IdleNotifierState::new(&dh, handle.clone()),
            idle_inhibit: IdleInhibitManagerState::new::<Self>(&dh),
            capture_source: ImageCaptureSourceState::new(),
            output_capture: OutputCaptureSourceState::new_with_filter::<Self, _>(&dh, trusted),
            toplevel_capture: ToplevelCaptureSourceState::new_with_filter::<Self, _>(&dh, trusted),
            copy_capture: ImageCopyCaptureState::new_with_filter::<Self, _>(&dh, trusted),
        };
        CursorShapeManagerState::new::<Self>(&dh);
        crate::screencopy::offer(&dh, |c| c.get_data::<Client>().is_none_or(|c| c.security.is_none()));
        smithay::wayland::virtual_pointer::VirtualPointerManagerState::new::<Self, _>(&dh, |c| {
            c.get_data::<Client>().is_none_or(|c| c.security.is_none())
        });
        TextInputManagerState::new::<Self>(&dh);
        InputMethodManagerState::new::<Self, _>(&dh, trusted);
        VirtualKeyboardManagerState::new::<Self, _>(&dh, trusted);
        RelativePointerManagerState::new::<Self>(&dh);
        PointerConstraintsState::new::<Self>(&dh);
        PointerGesturesState::new::<Self>(&dh);
        TabletManagerState::new::<Self>(&dh);
        SecurityContextState::new::<Self, _>(&dh, trusted);

        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&dh, "seat0");
        let pointer = seat.add_pointer();
        if seat.add_keyboard(XkbConfig::default(), 500, 30).is_err() {
            error!("The keyboard rules are missing. Is xkeyboard-config installed?");
            std::process::exit(1);
        }

        let mut binds = Binds::default();
        binds.set(config.get::<Shortcuts>().binds);

        match watcher {
            Ok(w) => {
                let added = handle.insert_source(Generic::new(w, Interest::READ, Mode::Level), |_, watcher, state| {
                    if watcher.changed() {
                        state.reload_config();
                    }
                    Ok(PostAction::Continue)
                });
                if added.is_err() {
                    warn!("Config changes won't be noticed.");
                }
            }
            Err(e) => warn!("Config changes won't be noticed: {e}"),
        }

        let ipc = Ipc::start(&handle, &socket);
        info!("Listening on {socket}");
        let count = set.desktops.count;
        let mut state = Self {
            running: true,
            seen: false,
            failed: false,
            repeat: KeyRepeat::new(handle.clone()),
            handle,
            dh,
            socket,
            clock,
            backend: Backend::None,
            proto,
            seats,
            seat,
            behind: Default::default(),
            pointer,
            popups: PopupManager::default(),
            popup_grab: None,
            config,
            set,
            binds,
            screens: vec![],
            screens_off: vec![],
            windows: vec![],
            next_id: 1,
            active: None,
            panel_focus: None,
            tab_sets: HashMap::new(),
            used: 0,
            arrangements: HashMap::new(),
            desktop_count: count,
            last_desktop: 1,
            shown_desktop: vec![],
            icons: HashMap::new(),
            switcher: None,
            cursor: CursorImageStatus::default_named(),
            own_cursor: None,
            cursor_hidden: false,
            cursor_moved: Duration::ZERO,
            cursor_watched: false,
            dnd_icon: None,
            bind_repeat: None,
            input: Default::default(),
            idle: Default::default(),
            end_with_shell: false,
            input_layout: 0,
            lock: Lock::default(),
            inhibitors: vec![],
            no_own_title: vec![],
            zoom: 1.0,
            spread: None,
            drawing: Drawing::default(),
            speeds: Default::default(),
            reader: Default::default(),
            fit: crate::fit::Fit::new(std::time::Instant::now()),
            ipc,
            captures: Captures::default(),
            x11: None,
            pads: None,
            dirty: true,
        };
        state.apply_keyboard();
        state
    }

    pub fn now(&self) -> Duration {
        self.clock.now().into()
    }

    /// Runs `f` later.
    pub fn after(&self, time: Duration, f: impl FnOnce(&mut Self) + 'static) -> Option<RegistrationToken> {
        let mut f = Some(f);
        self.handle
            .insert_source(Timer::from_duration(time), move |_, _, state| {
                if let Some(f) = f.take() {
                    f(state);
                }
                TimeoutAction::Drop
            })
            .ok()
    }

    /// The screen works. Start what belongs to the session.
    pub fn ready(&mut self, command: &[String]) {
        self.x11 = X11::start(&self.handle);
        self.follow_daylight();
        self.reader.switch(self.config.get::<iterum_components::ScreenReader>().enabled);
        // Services started by systemd and D-Bus need to know where the desktop is.
        let mut names = vec!["WAYLAND_DISPLAY", "ITERUM_SOCKET", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"];
        let mut update = Command::new("dbus-update-activation-environment");
        update.arg("--systemd");
        if self.x11.is_some() {
            names.push("DISPLAY");
        }
        if iterum_config::is_safe() {
            names.push("ITERUM_SAFE");
        }
        if !self.set.proxy.environment().is_empty() {
            names.extend(iterum_components::PROXY_WORDS);
        }
        update.args(names).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        self.set_environment(&mut update);
        if let Err(e) = update.status() {
            warn!("Services may not find the desktop: {e}");
        }
        MIDDLE_PASTES.store(self.set.mouse.middle_click_paste, std::sync::atomic::Ordering::Relaxed);
        self.follow_pads();
        if matches!(self.backend, Backend::Screen(_)) {
            self.follow_logind();
        }
        if !command.is_empty() {
            self.keep_running(command.to_vec(), 0);
        }
        for line in self.set.automation.startup.clone() {
            self.run(&line);
        }
        self.idle_reset();
        self.idle_check();
        self.happened(Event::Login, None);
    }

    /// Starts the part that changes buttons of controllers again, or ends it when nothing is to change.
    fn follow_pads(&mut self) {
        // It ends when it can't hear us any more.
        if let Some(mut old) = self.pads.take() {
            drop(old.stdin.take());
            std::thread::spawn(move || old.wait());
        }
        let wanted = |d: &iterum_components::Device| d.changes().iter().any(|c| (0x120..0x140).contains(&c.0));
        if !self.set.devices.devices.iter().any(wanted) {
            return;
        }
        let mut c = Command::new("iterumctl");
        c.args(["devices", "hold"]).stdin(Stdio::piped());
        self.pads = c.spawn().inspect_err(|e| warn!("Controllers keep their buttons: {e}")).ok();
    }

    /// The real controllers behind those with changed buttons. Games would count them, though nothing comes from them.
    fn quiet_pads(&self) -> String {
        let ids = iterum_system::controllers::all().into_iter().filter(|c| self.own(&c.name).is_some_and(|o| !o.changes().is_empty()));
        ids.filter_map(|c| c.id.split_once(':').map(|(v, p)| format!("0x{v}/0x{p}"))).collect::<Vec<_>>().join(",")
    }

    /// Services of the user and programs they start hear of another proxy. What is open already keeps the old one.
    fn tell_proxy(&self) {
        use iterum_components::PROXY_WORDS;
        let mut c = if self.set.proxy.environment().is_empty() {
            let mut c = Command::new("systemctl");
            c.args(["--user", "unset-environment"]);
            c
        } else {
            let mut c = Command::new("dbus-update-activation-environment");
            c.arg("--systemd");
            c
        };
        c.args(PROXY_WORDS).stdout(Stdio::null()).stderr(Stdio::null());
        self.spawn(c);
    }

    /// Tells the start animation that it can end, see `iterum-first-picture.service`.
    pub fn first_picture(&self) {
        if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR")
            && let Err(e) = std::fs::write(std::path::Path::new(&d).join("iterum.first-picture"), "")
        {
            warn!("The start animation isn't told that the desktop is there: {e}");
        }
    }

    pub fn set_environment(&self, c: &mut Command) {
        c.env("WAYLAND_DISPLAY", &self.socket)
            .env("ITERUM_SOCKET", iterum_ipc::socket_path(&self.socket))
            .env("XDG_CURRENT_DESKTOP", "Iterum")
            .env("XDG_SESSION_TYPE", "wayland")
            .env("XCURSOR_THEME", &self.set.pointer.theme)
            .env("XCURSOR_SIZE", self.set.pointer.size.to_string())
            .env("MOZ_ENABLE_WAYLAND", "1")
            .env("QT_QPA_PLATFORM", "wayland;xcb")
            // Qt 5 knows it by this name, and Qt 6 answers to it too. See `shell/src/dress.rs`.
            .env("QT_QPA_PLATFORMTHEME", "qt5ct")
            // Ours alone, see `iterum-session`.
            .env_remove("MALLOC_MMAP_THRESHOLD_");
        if crate::backend::screen::NO_GPU.load(std::sync::atomic::Ordering::Relaxed) {
            // Imitating a graphics chip for every program costs each a lot of memory.
            c.env("GSK_RENDERER", "cairo");
        }
        let quiet = self.pads.as_ref().map(|_| self.quiet_pads()).filter(|q| !q.is_empty());
        if let Some(q) = quiet {
            c.env("SDL_GAMECONTROLLER_IGNORE_DEVICES", q);
        }
        match &self.x11 {
            Some(x) => c.env("DISPLAY", x.name()),
            None => c.env_remove("DISPLAY"),
        };
        if self.set.typing {
            // Programs for Wayland find it by themselves. These are for X11, Qt, and games.
            c.env("XMODIFIERS", "@im=fcitx").env("QT_IM_MODULES", "wayland;fcitx").env("SDL_IM_MODULE", "fcitx");
        }
        for (name, value) in self.set.proxy.environment() {
            c.env(name, value);
        }
        for v in &self.set.automation.environment {
            c.env(&v.name, &v.value);
        }
    }

    /// Starts the shell, and starts it again if it ever ends. Windows stay open meanwhile.
    fn keep_running(&mut self, command: Vec<String>, tries: u32) {
        use smithay::reexports::calloop::channel;
        use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
        use std::os::unix::process::CommandExt;
        let mut c = Command::new(&command[0]);
        c.args(&command[1..]).stdin(Stdio::null()).process_group(0);
        self.set_environment(&mut c);
        // Without this each of its threads keeps memory of its own that it hardly uses.
        c.env("MALLOC_ARENA_MAX", "2");
        let started = std::time::Instant::now();
        let mut child = match c.spawn() {
            Ok(c) => c,
            Err(e) => return warn!("{} didn't start: {e}", command[0]),
        };
        let (tell, told) = channel::channel();
        std::thread::spawn(move || {
            let _ = tell.send(child.wait());
        });
        let _ = self.handle.insert_source(told, move |event, _, state| {
            let channel::Event::Msg(end) = event else { return };
            if !state.running {
                return;
            }
            if state.end_with_shell {
                state.running = false;
                return;
            }
            // At once the first time. If it keeps failing, less and less often.
            let tries = if started.elapsed().as_secs() > 30 { 0 } else { tries + 1 };
            let wait = std::time::Duration::from_millis(if tries < 2 { 50 } else { (250 << tries.min(6)).min(10_000) });
            warn!("{} ended ({}). It starts again.", command[0], end.map_or_else(|e| e.to_string(), |s| s.to_string()));
            // A desktop without its bar can't be used. The session then starts without the user's settings.
            if tries >= 5 && !iterum_config::is_safe() {
                warn!("{} doesn't stay. The desktop ends.", command[0]);
                (state.failed, state.running) = (true, false);
                return;
            }
            let command = command.clone();
            let _ = state.handle.insert_source(Timer::from_duration(wait), move |_, _, state| {
                state.keep_running(command.clone(), tries);
                TimeoutAction::Drop
            });
        });
    }

    pub fn run(&self, line: &str) {
        let mut c = Command::new("sh");
        c.args(["-c", line]);
        self.spawn(c);
    }

    pub fn spawn(&self, mut c: Command) {
        use std::os::unix::process::CommandExt;
        self.set_environment(&mut c);
        // A group of its own, so Ctrl+C in a terminal that started us doesn't reach it.
        c.stdin(Stdio::null()).process_group(0);
        match c.spawn() {
            // Waiting in a thread keeps finished programs from staying in the process list.
            Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
            Err(e) => warn!("{:?} didn't start: {e}", c.get_program()),
        }
    }

    /// The user's own picture has been read, so its colours are known.
    pub fn picture_read(&mut self, file: std::path::PathBuf, pixels: Vec<[u8; 3]>) {
        if let Ok(mut p) = PICTURE.lock() {
            *p = Some((file, pixels));
        }
        self.colors_changed();
    }

    /// Reads the colours again, for a new picture or because it became evening.
    fn colors_changed(&mut self) {
        let new = Settings::read(&self.config);
        if new.theme != self.set.theme || new.palette != self.set.palette || new.dark != self.set.dark {
            self.hold_look(&new);
            let old = std::mem::replace(&mut self.set, new);
            self.drawing.settings_changed(&old, &self.set);
            self.refresh_rules();
            self.redraw_all();
        }
    }

    /// Looks once a minute whether it became day or night.
    pub fn follow_daylight(&mut self) {
        if self.set.theme.scheme == iterum_components::Scheme::Auto {
            self.colors_changed();
        }
        if self.config.is_late() {
            self.reload_config();
        }
        let tone = self.config.get::<iterum_components::ScreenColors>().tone(crate::render::local_minute());
        if tone != self.set.tone {
            self.set.tone = tone;
            self.redraw_all();
        }
        self.after(Duration::from_secs(60), Self::follow_daylight);
    }

    pub fn reload_config(&mut self) {
        let changed = self.config.reload();
        for p in self.config.problems() {
            warn!("{p}");
        }
        let new = Settings::read(&self.config);
        if changed.is_empty() {
            // The files of single programs count for no part of the desktop itself, and neither do rules in the CSS.
            if new.apps != self.set.apps || new.rules != self.set.rules {
                self.set.apps = new.apps;
                self.set.rules = new.rules;
                self.refresh_rules();
                self.arrange_all();
                self.redraw_all();
            }
            return;
        }
        if changed.contains(&"screen-reader") {
            self.reader.switch(self.config.get::<iterum_components::ScreenReader>().enabled);
        }
        self.hold_look(&new);
        let old = std::mem::replace(&mut self.set, new);
        if changed.contains(&"shortcuts") {
            self.binds.set(self.config.get::<Shortcuts>().binds);
        }
        if old.keyboard != self.set.keyboard || old.devices != self.set.devices {
            self.apply_keyboard();
        }
        if old.mouse != self.set.mouse || old.touchpad != self.set.touchpad || old.devices != self.set.devices {
            self.apply_devices();
        }
        if old.devices != self.set.devices {
            self.follow_pads();
        }
        if old.screens != self.set.screens {
            self.apply_screens();
        }
        if old.pointer.hide_after != self.set.pointer.hide_after {
            self.watch_pointer();
        }
        if old.proxy.environment() != self.set.proxy.environment() {
            self.tell_proxy();
        }
        MIDDLE_PASTES.store(self.set.mouse.middle_click_paste, std::sync::atomic::Ordering::Relaxed);
        if old.desktops.count != self.set.desktops.count {
            self.desktop_count = self.set.desktops.count.max(self.last_used_desktop());
        }
        if old.tiling.layout != self.set.tiling.layout || old.rules.desktops != self.set.rules.desktops {
            self.apply_layouts(old.tiling.layout);
        }
        self.drawing.settings_changed(&old, &self.set);
        self.refresh_rules();
        self.arrange_all();
        self.redraw_all();
        self.happened(Event::ConfigChange, None);
    }

    /// Runs once after each round of events.
    pub fn after_events(&mut self) {
        self.popups.cleanup();
        if SOMEBODY_LEFT.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.check_clipboard();
            self.check_lock();
        }
        if self.dirty {
            self.dirty = false;
            self.send_state();
        }
        self.start_drawing();
        if let Err(e) = self.dh.flush_clients() {
            warn!("Wayland: {e}");
        }
    }

    /// Tells the shell when the clipboard became empty. Smithay doesn't report that,
    /// but a request for something nobody offers says whether there is an owner.
    fn check_clipboard(&mut self) {
        use smithay::wayland::selection::data_device::{SelectionRequestError, request_data_device_client_selection as request};
        let Ok(nowhere) = std::fs::File::open("/dev/null") else { return };
        if let Err(SelectionRequestError::NoSelection) = request(&self.seat, "iterum/nothing".into(), nowhere.into()) {
            self.ipc.tell_all(&iterum_ipc::Reply::Clipboard(vec![]));
        }
    }

    pub fn stop(&mut self) {
        info!("Stopping");
        self.x11 = None;
        self.ipc.stop();
    }

    /// Tells scripts and rules that something happened.
    pub fn happened(&mut self, event: Event, window: Option<u64>) {
        use iterum_schema::Choice;
        let w = window.and_then(|id| self.win(id));
        let (app, title, desktop) =
            w.map_or_else(|| (String::new(), String::new(), self.current_desktop()), |w| (w.app.clone(), w.title.clone(), w.desktop));
        let screen = w.map_or_else(|| self.active_screen_name(), |w| w.screen.clone());
        let name = self.desktop_name(desktop);
        self.ipc.tell_all(&iterum_ipc::Reply::Event {
            event: event.as_str().into(),
            window,
            app: app.clone(),
            title: title.clone(),
            desktop: if name.is_empty() { desktop.to_string() } else { name.clone() },
            screen: screen.clone(),
        });
        let fits = |p: &Option<String>, t: &str| p.as_ref().is_none_or(|p| crate::rules::matches(p, t));
        let rules: Vec<_> = self
            .set
            .automation
            .events
            .iter()
            .filter(|w| w.event == event && fits(&w.app, &app) && fits(&w.title, &title) && fits(&w.screen, &screen))
            .filter(|w| w.desktop.as_ref().is_none_or(|d| *d == desktop.to_string() || d.eq_ignore_ascii_case(&name)))
            .cloned()
            .collect();
        for r in rules {
            let action =
                if r.action == iterum_components::Action::None && !r.run.is_empty() { iterum_components::Action::Run } else { r.action };
            // Later, because the window may still be in the middle of opening.
            let what = crate::actions::Doing { action, to: r.to, app: r.open, run: r.run, amount: r.amount, window, then: vec![] };
            self.handle.insert_idle(move |state| state.act(&what));
        }
    }
}
