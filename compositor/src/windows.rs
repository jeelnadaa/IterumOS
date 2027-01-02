// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows: opening, placing, focus and everything that can be done to them.

use std::collections::HashMap;
use std::time::Duration;

use iterum_components::{DesktopRule, Event, LayoutKind, Moment, SplitWhich, TabPlace, WindowRule};
use smithay::desktop::{Window, WindowSurfaceType};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{self, State as Toplevel};
use smithay::reexports::wayland_server::Resource;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{IsAlive, Logical, Point, SERIAL_COUNTER, Serial, Size};
use smithay::wayland::compositor::with_states;
use smithay::wayland::foreign_toplevel_list::ForeignToplevelHandle;
use smithay::wayland::shell::xdg::{SurfaceCachedState, ToplevelSurface, XdgToplevelSurfaceData};

use crate::anim::{Tween, mix, play};
use crate::geometry::{Dir, Now, Rect, Snap, Zone, arrow, cascade, inset, keep_reachable, nearest, rect};
use crate::layout::Arrangement;
use crate::rules::{Facts, Situation, Style, combined, style};
use crate::state::State;

/// Who decides where a window is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The user, by dragging.
    Free,
    Maximized,
    Snapped(Zone),
    /// The layout of its desktop.
    Tiled,
}

/// A window that is being resized with the mouse.
#[derive(Clone, Copy, Debug)]
pub struct Resizing {
    pub left: bool,
    pub top: bool,
    /// The edge that must not move.
    pub right_edge: i32,
    pub bottom_edge: i32,
    /// Where it was put last. When it is somewhere else, something other than this has moved it.
    pub at: Point<i32, Logical>,
    /// The button was let go, and with this the program was told its last size.
    pub last: Option<Serial>,
}

pub struct Win {
    pub id: u64,
    pub window: Window,
    pub app: String,
    pub title: String,
    pub pid: Option<i32>,
    /// The program's picture, without our title bar and border.
    pub rect: Rect,
    /// Where it was before it was maximized, snapped or tiled.
    pub back: Option<Rect>,
    pub place: Place,
    pub fullscreen: bool,
    pub minimized: bool,
    /// In the place of its terminal, or the terminal behind it.
    pub swallowed: bool,
    pub on_top: bool,
    pub everywhere: bool,
    pub desktop: u32,
    pub hidden: Option<String>,
    /// Opened for somebody who works behind everything. See `behind.rs`.
    pub behind: bool,
    pub screen: String,
    /// The screen it was on before that was unplugged.
    pub home_screen: Option<String>,
    pub urgent: bool,
    pub tag: String,
    pub tabs: Option<u64>,
    pub used: u64,
    /// It has shown its first picture.
    pub mapped: bool,
    /// The program draws its own title bar.
    pub own_title: bool,
    pub x11: bool,
    pub parent: Option<u64>,
    pub rule: WindowRule,
    /// The desktop its rules chose when it opened.
    pub first_desktop: Option<String>,
    pub style: Style,
    pub resizing: Option<Resizing>,
    pub handle: ForeignToplevelHandle,
    pub opening: Option<Tween>,
    /// A picture of it is on the way out of its button. Hide it until that is done.
    pub emerging: bool,
    pub moving: Option<(Rect, Tween)>,
    /// It sways, because somebody drags it.
    pub wobble: Option<Box<crate::render::wobble::Wobble>>,
    pub fading: Option<(f64, Tween)>,
}

#[derive(Debug, Default)]
pub struct Tabs {
    pub members: Vec<u64>,
    pub current: u64,
    pub locked: bool,
    /// A terminal and the program started from it. Nobody sees that they belong together.
    pub swallowed: bool,
}

pub type TabSets = HashMap<u64, Tabs>;

impl Win {
    pub fn surface(&self) -> &WlSurface {
        self.toplevel().wl_surface()
    }

    pub fn toplevel(&self) -> &ToplevelSurface {
        self.window.toplevel().expect("X11 windows arrive as Wayland ones")
    }

    /// Height of what we draw above the program: tabs and title.
    pub fn head(&self, tab_height: i32) -> i32 {
        self.style.title + if self.tabs.is_some() && !self.swallowed && !self.fullscreen { tab_height } else { 0 }
    }

    /// With title bar and border.
    pub fn outer(&self, tab_height: i32) -> Rect {
        let (b, head) = (self.style.border, self.head(tab_height));
        rect(self.rect.loc.x - b, self.rect.loc.y - head - b, self.rect.size.w + 2 * b, self.rect.size.h + head + 2 * b)
    }

    fn inner(&self, outer: Rect, tab_height: i32) -> Rect {
        let (b, head) = (self.style.border, self.head(tab_height));
        rect(outer.loc.x + b, outer.loc.y + b + head, (outer.size.w - 2 * b).max(1), (outer.size.h - 2 * b - head).max(1))
    }

    pub fn tiled(&self) -> bool {
        self.place == Place::Tiled
    }

    pub fn limits(&self) -> (Size<i32, Logical>, Size<i32, Logical>) {
        let (mut min, mut max) = with_states(self.surface(), |s| {
            let mut s = s.cached_state.get::<SurfaceCachedState>();
            let s = s.current();
            (s.min_size, s.max_size)
        });
        let r = &self.rule;
        min.w = min.w.max(r.min_width.unwrap_or(0) as i32).max(1);
        min.h = min.h.max(r.min_height.unwrap_or(0) as i32).max(1);
        let cap = |now: i32, rule: Option<u32>| match (now, rule) {
            (0, r) => r.map_or(i32::MAX, |r| r as i32),
            (n, r) => r.map_or(n, |r| n.min(r as i32)),
        };
        max.w = cap(max.w, r.max_width).max(min.w);
        max.h = cap(max.h, r.max_height).max(min.h);
        (min, max)
    }

    /// Where it is drawn right now, while it moves.
    pub fn shown(&self, now: Duration) -> Rect {
        match &self.moving {
            Some((from, t)) => {
                let p = t.progress(now);
                let m = |a: i32, b: i32| mix(f64::from(a), f64::from(b), p).round() as i32;
                let to = self.rect;
                rect(m(from.loc.x, to.loc.x), m(from.loc.y, to.loc.y), m(from.size.w, to.size.w).max(1), m(from.size.h, to.size.h).max(1))
            }
            None => self.rect,
        }
    }
}

impl State {
    pub fn win(&self, id: u64) -> Option<&Win> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn win_mut(&mut self, id: u64) -> Option<&mut Win> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    pub fn win_of(&self, surface: &WlSurface) -> Option<&Win> {
        self.windows.iter().find(|w| w.surface() == surface)
    }

    pub fn tab_height(&self) -> i32 {
        (self.set.tabs.height + self.set.tabs.gap_below) as i32
    }

    pub fn is_current_tab(&self, w: &Win) -> bool {
        w.tabs.and_then(|t| self.tab_sets.get(&t)).is_none_or(|t| t.current == w.id)
    }

    /// Belongs to what its screen shows now, minimized or not.
    pub fn is_here(&self, w: &Win) -> bool {
        self.screen(&w.screen).is_some_and(|s| match &w.hidden {
            Some(h) => s.hidden.as_ref() == Some(h),
            None => w.everywhere || s.desktop == w.desktop,
        })
    }

    pub fn is_visible(&self, w: &Win) -> bool {
        w.mapped && !w.minimized && self.is_here(w) && self.is_current_tab(w)
    }

    // -- opening and closing

    pub fn open_window(&mut self, surface: ToplevelSurface) {
        let id = self.next_id;
        self.next_id += 1;
        let screen = self.active_screen_name();
        let (desktop, hidden) = self.screen(&screen).map_or((1, None), |s| (s.desktop, s.hidden.clone()));
        let client = surface.wl_surface().client();
        let pid = client.and_then(|c| c.get_credentials(&self.dh).ok()).map(|c| c.pid);
        let x11 =
            pid.is_some_and(|p| std::fs::read_to_string(format!("/proc/{p}/comm")).is_ok_and(|c| c.trim().starts_with("xwayland-sat")));
        let handle = self.proto.toplevels.new_toplevel::<Self>(String::new(), String::new());
        let own_title = !self.no_own_title.contains(surface.wl_surface());
        self.windows.push(Win {
            id,
            window: Window::new_wayland_window(surface),
            app: String::new(),
            title: String::new(),
            pid,
            rect: rect(0, 0, 1, 1),
            back: None,
            place: Place::Free,
            fullscreen: false,
            minimized: false,
            swallowed: false,
            on_top: false,
            everywhere: false,
            desktop,
            hidden,
            behind: false,
            screen,
            home_screen: None,
            urgent: false,
            tag: String::new(),
            tabs: None,
            used: 0,
            mapped: false,
            own_title,
            x11,
            parent: None,
            rule: WindowRule::default(),
            first_desktop: None,
            style: style(&self.set.windows, &self.set.title, &DesktopRule::default(), &WindowRule::default(), Situation::default()),
            resizing: None,
            handle,
            opening: None,
            emerging: false,
            moving: None,
            wobble: None,
            fading: None,
        });
    }

    /// The program has said what it is. Decide where the window goes and how large it is.
    pub fn first_configure(&mut self, id: u64) {
        self.read_names(id);
        let Some(w) = self.win(id) else { return };
        let parent = w.toplevel().parent().and_then(|p| self.win_of(&p)).map(|p| (p.id, p.desktop, p.hidden.clone(), p.screen.clone()));
        let r = w.rule.clone();
        if let Some((pid, desktop, hidden, screen)) = parent
            && let Some(w) = self.win_mut(id)
        {
            (w.parent, w.desktop, w.hidden, w.screen) = (Some(pid), desktop, hidden, screen);
        }
        if let Some(s) = r.screen.as_ref().and_then(|s| self.find_screen(s, &self.active_screen_name())) {
            let desktop = self.screen(&s).map_or(1, |s| s.desktop);
            if let Some(w) = self.win_mut(id) {
                (w.screen, w.desktop) = (s, desktop);
            }
        }
        if let Some(d) = r.desktop.as_ref().and_then(|d| self.find_desktop(d)) {
            self.desktop_count = self.desktop_count.max(d);
            if let Some(w) = self.win_mut(id) {
                (w.desktop, w.hidden) = (d, None);
            }
        }
        if let (Some(h), Some(w)) = (&r.hidden_desktop, self.win_mut(id)) {
            w.hidden = Some(h.clone());
        }
        self.put_behind(id);
        let Some(w) = self.win(id) else { return };
        let (min, max) = w.limits();
        let fixed = min == max && max.w < i32::MAX;
        let dialog = w.parent.is_some() || fixed;
        let kind = self.arrangement_kind(w.desktop, w.hidden.is_some());
        let tile = r.floating.map_or(kind != LayoutKind::Floating && !(dialog && self.set.tiling.float_dialogs), |f| !f);
        let maximized = r.maximized.unwrap_or(false) || self.pending(id, Toplevel::Maximized);
        let fullscreen = r.fullscreen.unwrap_or(false) || self.pending(id, Toplevel::Fullscreen);
        let size: Option<Size<i32, Logical>> = r.width.zip(r.height).map(|(w, h)| (w as i32, h as i32).into());
        if let Some(w) = self.win_mut(id) {
            w.on_top = r.always_on_top.unwrap_or(false);
            w.everywhere = r.all_desktops.unwrap_or(false);
            w.tag = r.tag.clone().unwrap_or_default();
            w.first_desktop.clone_from(&r.desktop);
            w.fullscreen = fullscreen;
            w.place = if maximized {
                Place::Maximized
            } else if tile {
                Place::Tiled
            } else {
                Place::Free
            };
        }
        self.restyle(id);
        self.tell_edges(id);
        let Some(w) = self.win(id) else { return };
        let bounds = self.usable(&w.screen).size;
        w.toplevel().with_pending_state(|s| {
            s.bounds = Some(bounds);
            s.size = size;
        });
        if w.tiled() {
            // The layout knows its size already, so the first picture has the right one.
            let (desktop, screen) = (w.desktop, w.screen.clone());
            if w.hidden.is_none() {
                self.tile(id);
                self.arrange(desktop, &screen);
            }
        } else if maximized || fullscreen {
            self.fit(id);
        }
        if let Some(w) = self.win(id) {
            w.toplevel().send_configure();
        }
    }

    fn pending(&self, id: u64, state: xdg_toplevel::State) -> bool {
        self.win(id).is_some_and(|w| w.toplevel().with_pending_state(|s| s.states.contains(state)))
    }

    /// The first picture is here.
    pub fn show_window(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let size = w.window.geometry().size;
        if size.w <= 0 || size.h <= 0 {
            return;
        }
        // Many programs only set their title after they open, so look at the rules once more.
        let known = w.first_desktop.clone();
        self.read_names(id);
        let late = self.win(id).and_then(|w| w.rule.desktop.clone()).filter(|d| Some(d) != known.as_ref());
        if let Some(d) = late.and_then(|d| self.find_desktop(&d)) {
            self.put_on_desktop(id, d);
        }
        let Some(w) = self.win(id) else { return };
        let (r, screen, tab) = (w.rule.clone(), w.screen.clone(), self.tab_height());
        if w.place == Place::Free && !w.fullscreen {
            let area = self.usable(&screen);
            let wanted = w.outer(tab);
            let outer = (size.w + wanted.size.w - w.rect.size.w, size.h + wanted.size.h - w.rect.size.h);
            let taken: Vec<_> = self.windows.iter().filter(|o| o.id != id && self.is_visible(o)).map(|o| o.outer(tab).loc).collect();
            let place = match w.parent.and_then(|p| self.win(p)) {
                // Dialogs go over the window they belong to.
                Some(p) => {
                    let p = p.outer(tab);
                    rect(p.loc.x + (p.size.w - outer.0) / 2, p.loc.y + (p.size.h - outer.1) / 2, outer.0, outer.1)
                }
                None if r.center == Some(true) => cascade(outer, area, &[]),
                None => cascade(outer, area, &taken),
            };
            let place = rect(r.x.map_or(place.loc.x, |x| area.loc.x + x), r.y.map_or(place.loc.y, |y| area.loc.y + y), outer.0, outer.1);
            let place = keep_reachable(place, area);
            let inner = w.inner(place, tab);
            if let Some(w) = self.win_mut(id) {
                w.rect = rect(inner.loc.x, inner.loc.y, size.w, size.h);
            }
            self.size_hidden(id);
        }
        let now = self.now();
        let animate = r.animate != Some(false);
        let opening = play(Moment::WindowOpen, &self.set.animations, self.no_movement()).filter(|_| animate).map(|p| Tween::new(now, p));
        if let Some(w) = self.win_mut(id) {
            w.mapped = true;
            w.opening = opening;
            w.moving = None;
        }
        let join = self.set.tabs.join_new && self.win(id).is_some_and(|w| w.parent.is_none());
        let front = self.active;
        let behind = self.win(id).is_some_and(|w| w.behind);
        if behind {
            // Whoever works at the front doesn't notice it.
            self.keep_behind_awake();
        } else if r.focus_on_open.unwrap_or(true) && r.focusable != Some(false) && !self.lock.active {
            self.focus(id);
        } else {
            self.raise(id);
        }
        if let Some(t) = self.terminal_of(id) {
            for i in [id, t] {
                if let Some(w) = self.win_mut(i) {
                    w.swallowed = true;
                }
            }
            self.join_tabs(id, t);
            if let Some(t) = self.win(id).and_then(|w| w.tabs).and_then(|t| self.tab_sets.get_mut(&t)) {
                t.swallowed = true;
            }
        }
        if let Some(f) = front.filter(|f| join && self.win(*f).is_some_and(|w| w.tabs.is_some())) {
            self.join_tabs(id, f);
        }
        if animate
            && self.unfold(id)
            && let Some(w) = self.win_mut(id)
        {
            w.emerging = true;
            w.opening = None;
        }
        self.happened(Event::WindowOpen, Some(id));
        self.redraw_all();
    }

    /// The terminal a new window was started from, when it should take its place.
    fn terminal_of(&self, id: u64) -> Option<u64> {
        if !self.set.windows.swallow_terminals {
            return None;
        }
        let w = self.win(id).filter(|w| w.parent.is_none() && !crate::input::is_terminal(&w.app))?;
        let mut pid = w.pid?;
        // From the program up to who started it, and who started that.
        for _ in 0..12 {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // The name in brackets can have any sign in it, also a bracket.
            pid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
            let all: Vec<&Win> = self.windows.iter().filter(|t| t.pid == Some(pid) && crate::input::is_terminal(&t.app)).collect();
            match all.as_slice() {
                [] if pid > 1 => {}
                [one] => return (one.tabs.is_none() && self.is_visible(one)).then_some(one.id),
                // One program with several windows doesn't say which of them it was. The one in use is most likely.
                many => return many.iter().filter(|t| t.tabs.is_none() && self.is_visible(t)).max_by_key(|t| t.used).map(|t| t.id),
            }
        }
        None
    }

    /// Windows on a hidden desktop are as large as the user wants it, in the middle of the screen.
    pub fn size_hidden(&mut self, id: u64) {
        let share = self.set.tiling.hidden_desktop_size;
        let tab = self.tab_height();
        let Some(w) = self.win(id).filter(|w| w.hidden.is_some() && w.parent.is_none() && w.rule.width.is_none()) else { return };
        let area = self.usable(&w.screen);
        let (width, height) = ((f64::from(area.size.w) * share) as i32, (f64::from(area.size.h) * share) as i32);
        let outer = rect(area.loc.x + (area.size.w - width) / 2, area.loc.y + (area.size.h - height) / 2, width, height);
        let inner = w.inner(outer, tab);
        self.set_rect(id, inner, false);
    }

    pub fn close_window(&mut self, surface: &WlSurface) {
        let Some(id) = self.win_of(surface).map(|w| w.id) else { return };
        self.snapshot(id, Moment::WindowClose);
        self.happened(Event::WindowClose, Some(id));
        self.leave_tabs(id);
        self.untile(id);
        let Some(i) = self.windows.iter().position(|w| w.id == id) else { return };
        let gone = self.windows.remove(i);
        self.proto.toplevels.remove_toplevel(&gone.handle);
        self.shown_desktop.retain(|s| *s != id);
        if self.active == Some(id) {
            self.active = None;
            let next = gone.parent.filter(|p| self.win(*p).is_some_and(|w| self.is_visible(w)));
            let main = || {
                let a = self.arrangements.get(&(gone.desktop, gone.screen.clone())).filter(|_| gone.tiled())?;
                a.main_window().filter(|m| self.set.layout.master.focus_main_on_close && self.win(*m).is_some_and(|w| self.is_visible(w)))
            };
            let next = next.or_else(main);
            match next.or_else(|| self.recent(&gone.screen)) {
                Some(n) => self.focus(n),
                None => self.update_focus(),
            }
        }
        self.arrange(gone.desktop, &gone.screen);
        self.tidy_desktops();
        self.dirty = true;
        self.redraw_all();
    }

    /// The window that was used last among those visible on a screen.
    pub fn recent(&self, screen: &str) -> Option<u64> {
        let good = |w: &&Win| self.is_visible(w) && w.rule.focusable != Some(false);
        self.windows.iter().filter(good).max_by_key(|w| (w.screen == screen, w.hidden.is_some(), w.used)).map(|w| w.id)
    }

    /// Title and program name, and the rules that follow from them.
    pub fn read_names(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let (app, title) = with_states(w.surface(), |s| {
            let Some(d) = s.data_map.get::<XdgToplevelSurfaceData>() else { return Default::default() };
            let d = d.lock().expect("not poisoned");
            (d.app_id.clone().unwrap_or_default(), d.title.clone().unwrap_or_default())
        });
        if w.app == app && w.title == title {
            return;
        }
        if let Some(w) = self.win_mut(id) {
            w.handle.send_app_id(&app);
            w.handle.send_title(&title);
            w.handle.send_done();
            (w.app, w.title) = (app, title);
        }
        self.restyle(id);
        self.dirty = true;
        self.redraw_window(id);
    }

    pub fn desktop_rule(&self, number: u32) -> DesktopRule {
        let name = self.desktop_name(number);
        let own = self
            .set
            .rules
            .desktops
            .iter()
            .find(|r| r.desktop == number.to_string() || (!name.is_empty() && r.desktop.eq_ignore_ascii_case(&name)));
        own.cloned().unwrap_or_default()
    }

    /// Works out the rules and look of a window again.
    pub fn restyle(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let name = self.desktop_name(w.desktop);
        let focused = self.active == Some(id);
        let rule = combined(
            &self.set.rules.windows,
            &Facts {
                app: &w.app,
                title: &w.title,
                tag: &w.tag,
                x11: w.x11,
                focused,
                floating: !w.tiled(),
                desktop: w.desktop,
                desktop_name: &name,
            },
        );
        let alone = w.tiled()
            && self.set.windows.smart_gaps
            && self.arrangements.get(&(w.desktop, w.screen.clone())).is_some_and(|a| a.windows().len() == 1);
        let situation = Situation {
            focused,
            fullscreen: w.fullscreen,
            fills: w.place == Place::Maximized || alone,
            own_title: w.own_title,
            ours: is_ours(&w.app),
        };
        let new = style(self.set.windows_of(&w.app), self.set.title_of(&w.app), &self.desktop_rule(w.desktop), &rule, situation);
        let old_opacity = w.style.opacity;
        let now = self.now();
        let fade = play(Moment::Fade, &self.set.animations, self.no_movement()).map(|p| Tween::new(now, p));
        if let Some(w) = self.win_mut(id) {
            if w.mapped && (old_opacity - new.opacity).abs() > 0.01 {
                w.fading = fade.map(|f| (old_opacity, f));
            }
            w.rule = rule;
            w.style = new;
        }
    }

    pub fn refresh_rules(&mut self) {
        let ids: Vec<u64> = self.windows.iter().map(|w| w.id).collect();
        for id in ids {
            let before = self.win(id).map(|w| w.outer(self.tab_height()));
            self.restyle(id);
            self.tell_edges(id);
            // Keep the frame in place when the title bar or border changes size.
            let tab = self.tab_height();
            if let (Some(b), Some(w)) = (before, self.win_mut(id))
                && w.mapped
                && w.place == Place::Free
                && !w.fullscreen
            {
                let inner = w.inner(b, tab);
                w.rect.loc = inner.loc;
            }
            self.fit(id);
        }
    }

    // -- focus

    pub fn focus(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        if w.rule.focusable == Some(false) || !w.mapped {
            return;
        }
        if let Some(t) = w.tabs
            && self.tab_sets.get(&t).is_some_and(|t| t.current != id)
        {
            self.show_tab(id);
        }
        let old = self.active;
        self.active = Some(id);
        self.panel_focus = None;
        if self.set.windows.raise_on_focus {
            self.raise(id);
        }
        if old != Some(id) {
            self.used += 1;
            let used = self.used;
            if let Some(w) = self.win_mut(id) {
                w.used = used;
                w.urgent = false;
            }
            for i in old.into_iter().chain([id]) {
                self.restyle(i);
            }
            self.dirty = true;
            self.happened(Event::WindowFocus, Some(id));
            if self.win(id).is_some_and(|w| w.tiled()) {
                // Scrolling moves to the focused column.
                let (d, s) = self.win(id).map(|w| (w.desktop, w.screen.clone())).unwrap_or_default();
                self.arrange(d, &s);
            }
            self.redraw_all();
        }
        self.update_focus();
    }

    pub fn raise(&mut self, id: u64) {
        // Its dialogs come along and stay in front of it.
        let mut order = vec![id];
        let mut i = 0;
        while i < order.len() {
            let children: Vec<u64> =
                self.windows.iter().filter(|w| w.parent == Some(order[i]) && !order.contains(&w.id)).map(|w| w.id).collect();
            order.extend(children);
            i += 1;
        }
        for id in order {
            if let Some(i) = self.windows.iter().position(|w| w.id == id) {
                let w = self.windows.remove(i);
                self.windows.push(w);
            }
        }
        // Stable, so the order inside each group stays.
        self.windows.sort_by_key(|w| (w.hidden.is_some(), !w.tiled() || w.fullscreen, w.on_top));
        self.redraw_all();
    }

    /// Gives the keyboard to whoever should have it.
    pub fn update_focus(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let target = self.wanted_focus();
        for w in &self.windows {
            let on = self.active == Some(w.id) && !self.lock.active;
            if w.window.set_activated(on) && w.toplevel().is_initial_configure_sent() {
                w.toplevel().send_pending_configure();
            }
        }
        if keyboard.is_grabbed() && self.lock.active {
            keyboard.unset_grab(self);
        }
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
            self.dirty = true;
        }
    }

    fn wanted_focus(&self) -> Option<WlSurface> {
        use smithay::desktop::layer_map_for_output;
        use smithay::wayland::shell::wlr_layer::{KeyboardInteractivity, Layer};
        if self.lock.active {
            let screen = self.active_screen_name();
            let s = self.lock.surfaces.get(&screen).or_else(|| self.lock.surfaces.values().next());
            return s.map(|s| s.wl_surface().clone());
        }
        // A menu that takes all keys, such as Start or the switcher.
        for s in &self.screens {
            let map = layer_map_for_output(&s.output);
            for layer in [Layer::Overlay, Layer::Top] {
                let hit = map.layers_on(layer).rev().find(|l| {
                    l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                        && crate::handlers::has_picture(l.wl_surface())
                });
                if let Some(l) = hit {
                    return Some(l.wl_surface().clone());
                }
            }
        }
        if let Some(p) = self.panel_focus.as_ref().filter(|p| p.alive()) {
            return Some(p.clone());
        }
        self.active.and_then(|id| self.win(id)).filter(|w| self.is_visible(w)).map(|w| w.surface().clone())
    }

    // -- placing

    pub fn arrangement_kind(&self, desktop: u32, hidden: bool) -> LayoutKind {
        if hidden {
            return LayoutKind::Floating;
        }
        self.arrangements
            .iter()
            .find(|((d, _), _)| *d == desktop)
            .map(|(_, a)| a.kind)
            .or(self.desktop_rule(desktop).layout)
            .unwrap_or(self.set.tiling.layout)
    }

    pub fn layout_settings(&self, desktop: u32) -> crate::layout::Settings {
        let r = self.desktop_rule(desktop);
        let mut s = self.set.layout.clone();
        s.gap_inner = r.gap_inner.map_or(s.gap_inner, |g| g as i32);
        s.gap_outer = r.gap_outer.map_or(s.gap_outer, |g| g as i32);
        s
    }

    /// Hands a window to the layout of its desktop.
    pub fn tile(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let (desktop, screen, rect_now) = (w.desktop, w.screen.clone(), w.rect);
        let kind = self.arrangement_kind(desktop, false);
        let kind = if kind == LayoutKind::Floating { LayoutKind::Dwindle } else { kind };
        let area = self.usable(&screen);
        let s = self.layout_settings(desktop);
        let current = self.active.filter(|a| self.win(*a).is_some_and(|w| w.desktop == desktop && w.screen == screen));
        let pointer = self.pointer.current_location();
        let current = match s.dwindle.splits {
            SplitWhich::Pointer if kind == LayoutKind::Dwindle => {
                let under =
                    self.windows.iter().rev().find(|w| {
                        w.id != id && w.tiled() && w.desktop == desktop && w.screen == screen && w.rect.to_f64().contains(pointer)
                    });
                under.map(|w| w.id).or(current)
            }
            _ => current,
        };
        let first = current.and_then(|c| self.win(c)).is_some_and(|w| {
            let m = w.rect.loc + w.rect.size.downscale(2);
            if w.rect.size.w >= w.rect.size.h { pointer.x < f64::from(m.x) } else { pointer.y < f64::from(m.y) }
        });
        self.arrangements.entry((desktop, screen)).or_insert_with(|| Arrangement::new(kind)).add(id, current, area, &s, first);
        if let Some(w) = self.win_mut(id) {
            if w.mapped && w.place == Place::Free {
                w.back = Some(rect_now);
            }
            w.place = Place::Tiled;
        }
    }

    pub fn untile(&mut self, id: u64) {
        for a in self.arrangements.values_mut() {
            a.remove(id);
        }
    }

    pub fn arrange_all(&mut self) {
        let keys: Vec<(u32, String)> = self.arrangements.keys().cloned().collect();
        for (d, s) in keys {
            self.arrange(d, &s);
        }
        let ids: Vec<u64> = self.windows.iter().filter(|w| !w.tiled() && (w.place != Place::Free || w.fullscreen)).map(|w| w.id).collect();
        for id in ids {
            self.fit(id);
        }
    }

    pub fn arrange(&mut self, desktop: u32, screen: &str) {
        if self.screen(screen).is_none() {
            return;
        }
        let area = self.usable(screen);
        let s = self.layout_settings(desktop);
        let current = self.active;
        let tab = self.tab_height();
        let Some(a) = self.arrangements.get_mut(&(desktop, screen.to_string())) else { return };
        for (id, outer) in a.place(area, current, &s) {
            self.restyle(id);
            let Some(w) = self.win(id) else { continue };
            if !w.fullscreen {
                let inner = w.inner(outer, tab);
                self.set_rect(id, inner, true);
            }
        }
        self.redraw(screen);
    }

    /// Puts a maximized, snapped or fullscreen window in its place.
    pub fn fit(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let (screen, tab) = (w.screen.clone(), self.tab_height());
        let Some(whole) = self.screen(&screen).map(|s| s.rect) else { return };
        let target = if w.fullscreen {
            whole
        } else {
            match w.place {
                Place::Maximized => w.inner(self.usable(&screen), tab),
                Place::Snapped(z) => w.inner(z.place(self.usable(&screen), self.set.snapping.gap as i32), tab),
                Place::Free | Place::Tiled => return,
            }
        };
        self.set_rect(id, target, true);
    }

    /// Asks the program for a size and moves the window there.
    pub fn set_rect(&mut self, id: u64, target: Rect, animate: bool) {
        let now = self.now();
        let moves = play(Moment::WindowMove, &self.set.animations, self.no_movement()).map(|p| Tween::new(now, p));
        let Some(w) = self.win_mut(id) else { return };
        if w.rect != target {
            let from = w.shown(now);
            w.moving = moves
                .filter(|_| animate && w.mapped && w.opening.is_none() && w.resizing.is_none() && w.rule.animate != Some(false))
                .map(|t| (from, t));
            w.rect = target;
        }
        let size = target.size;
        w.toplevel().with_pending_state(|s| s.size = Some(size));
        if w.toplevel().is_initial_configure_sent() {
            w.toplevel().send_pending_configure();
        }
        let screen = w.screen.clone();
        self.redraw(&screen);
        self.dirty = true;
    }

    /// Tells the program whether it is maximized, fullscreen or tiled, which
    /// decides about its shadow and round corners.
    pub fn tell_edges(&mut self, id: u64) {
        let has_bars = self.set.title.enabled;
        let Some(w) = self.win(id) else { return };
        let (place, full) = (w.place, w.fullscreen);
        w.toplevel().with_pending_state(|s| {
            let mut set = |state: Toplevel, on: bool| {
                if on {
                    s.states.set(state)
                } else {
                    s.states.unset(state)
                };
            };
            set(Toplevel::Fullscreen, full);
            set(Toplevel::Maximized, place == Place::Maximized && !full);
            // Without title bars every window must be drawn flat, or programs add their own.
            let flat = matches!(place, Place::Tiled | Place::Snapped(_)) || !has_bars;
            for t in [Toplevel::TiledLeft, Toplevel::TiledRight, Toplevel::TiledTop, Toplevel::TiledBottom] {
                set(t, flat);
            }
        });
        if w.toplevel().is_initial_configure_sent() {
            w.toplevel().send_pending_configure();
        }
    }

    pub fn set_place(&mut self, id: u64, place: Place) {
        let Some(w) = self.win(id) else { return };
        if w.place == place {
            return;
        }
        let (old, now, desktop, screen, hidden) = (w.place, w.rect, w.desktop, w.screen.clone(), w.hidden.is_some());
        if old == Place::Tiled {
            self.untile(id);
        }
        if let Some(w) = self.win_mut(id) {
            if old == Place::Free && w.mapped {
                w.back = Some(now);
            }
            w.place = place;
        }
        if place == Place::Tiled && !hidden {
            self.tile(id);
        }
        self.restyle(id);
        self.tell_edges(id);
        if place == Place::Free {
            let area = self.usable(&screen);
            let tab = self.tab_height();
            if let Some(w) = self.win(id) {
                let r = w.back.unwrap_or_else(|| w.inner(inset(area, area.size.h / 8), tab));
                let outer = Win::outer_of(w, r, tab);
                let r = w.inner(keep_reachable(outer, area), tab);
                self.set_rect(id, r, true);
            }
        } else {
            self.fit(id);
        }
        self.arrange(desktop, &screen);
        self.raise(id);
        self.dirty = true;
    }

    pub fn toggle_maximize(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let back = if self.arrangement_kind(w.desktop, w.hidden.is_some()) != LayoutKind::Floating && w.rule.floating != Some(true) {
            Place::Tiled
        } else {
            Place::Free
        };
        self.set_place(id, if w.place == Place::Maximized { back } else { Place::Maximized });
    }

    pub fn set_fullscreen(&mut self, id: u64, on: bool, screen: Option<String>) {
        let Some(w) = self.win_mut(id) else { return };
        if w.fullscreen == on {
            return;
        }
        if on && w.place == Place::Free && w.mapped {
            w.back = Some(w.rect);
        }
        w.fullscreen = on;
        if let Some(s) = screen {
            w.screen = s;
        }
        let (place, back, desktop, screen) = (w.place, w.back, w.desktop, w.screen.clone());
        self.restyle(id);
        self.tell_edges(id);
        if on {
            self.fit(id);
        } else {
            match (place, back) {
                (Place::Free, Some(r)) => self.set_rect(id, r, true),
                (Place::Free, None) => {}
                (Place::Tiled, _) => self.arrange(desktop, &screen),
                _ => self.fit(id),
            }
        }
        self.raise(id);
        self.happened(if on { Event::FullscreenStart } else { Event::FullscreenEnd }, Some(id));
        self.dirty = true;
    }

    pub fn snap(&mut self, id: u64, what: Snap) {
        match what {
            Snap::To(z) => self.set_place(id, Place::Snapped(z)),
            Snap::Maximize => self.set_place(id, Place::Maximized),
            Snap::Restore => self.set_place(id, Place::Free),
            Snap::Minimize => self.minimize(id),
            Snap::NextScreen(d) => {
                let Some(from) = self.win(id).map(|w| w.screen.clone()) else { return };
                let name = if d == Dir::Left { "left" } else { "right" };
                if let Some(s) = self.find_screen(name, &from) {
                    self.put_on_screen(id, &s);
                    // Comes in from the other side.
                    self.set_place(id, Place::Snapped(if d == Dir::Left { Zone::RIGHT } else { Zone::LEFT }));
                    self.fit(id);
                }
            }
        }
    }

    pub fn snap_arrow(&mut self, id: u64, dir: Dir) {
        let Some(w) = self.win(id) else { return };
        if w.tiled() {
            let (d, s) = (w.desktop, w.screen.clone());
            self.shift_tile(id, dir, d, &s);
            return;
        }
        let now = match w.place {
            Place::Free | Place::Tiled => Now::Free,
            Place::Maximized => Now::Maximized,
            Place::Snapped(z) => Now::In(z),
        };
        let what = arrow(now, dir);
        self.snap(id, what);
        if matches!(what, Snap::To(_)) {
            self.offer_rest(id);
        }
    }

    /// Asks the shell to offer other windows for the space beside a snapped one.
    pub fn offer_rest(&mut self, id: u64) {
        if self.set.snapping.suggest {
            let what = iterum_components::Action::SnapLayouts;
            self.act(&crate::actions::Doing { window: Some(id), ..crate::actions::Doing::just(what, "suggest") });
        }
    }

    fn shift_tile(&mut self, id: u64, dir: Dir, desktop: u32, screen: &str) {
        let area = self.usable(screen);
        let s = self.layout_settings(desktop);
        let moved = self.arrangements.get_mut(&(desktop, screen.to_string())).is_some_and(|a| a.shift(id, dir, area, &s));
        if moved {
            self.arrange(desktop, screen);
        } else if let Some(other) = self.find_screen(dir_name(dir), screen) {
            self.put_on_screen(id, &other);
        }
    }

    pub fn move_in(&mut self, id: u64, dir: Dir, by: i32) {
        let Some(w) = self.win(id) else { return };
        if w.tiled() {
            let (d, s) = (w.desktop, w.screen.clone());
            self.shift_tile(id, dir, d, &s);
        } else if w.place == Place::Free && !w.fullscreen {
            let mut r = w.rect;
            match dir {
                Dir::Left => r.loc.x -= by,
                Dir::Right => r.loc.x += by,
                Dir::Up => r.loc.y -= by,
                Dir::Down => r.loc.y += by,
            }
            let tab = self.tab_height();
            let r = w.inner(keep_reachable(w.outer_of(r, tab), self.usable(&w.screen)), tab);
            self.set_rect(id, r, true);
        }
    }

    /// Puts the upper left corner of a floating window, its title bar included, at a place on its screen.
    pub fn move_exactly(&mut self, id: u64, (x, y): (i32, i32)) {
        let Some(w) = self.win(id).filter(|w| w.place == Place::Free && !w.fullscreen) else { return };
        let tab = self.tab_height();
        let corner = self.screen(&w.screen).map(|s| s.rect.loc).unwrap_or_default();
        let outer = Rect { loc: (corner.x + x, corner.y + y).into(), ..w.outer(tab) };
        let r = w.inner(keep_reachable(outer, self.usable(&w.screen)), tab);
        self.set_rect(id, r, true);
    }

    pub fn resize_in(&mut self, id: u64, dir: Dir, by: i32) {
        let Some(w) = self.win(id) else { return };
        if w.tiled() {
            let (d, screen) = (w.desktop, w.screen.clone());
            let (area, s) = (self.usable(&screen), self.layout_settings(d));
            if let Some(a) = self.arrangements.get_mut(&(d, screen.clone())) {
                a.resize(id, dir, by, area, &s);
            }
            self.arrange(d, &screen);
        } else if w.place == Place::Free {
            let (min, max) = w.limits();
            let mut r = w.rect;
            match dir {
                Dir::Left => r.size.w -= by,
                Dir::Right => r.size.w += by,
                Dir::Up => r.size.h -= by,
                Dir::Down => r.size.h += by,
            }
            r.size.w = r.size.w.clamp(min.w.max(80), max.w);
            r.size.h = r.size.h.clamp(min.h.max(40), max.h);
            self.set_rect(id, r, true);
        }
    }

    /// Gives a floating window this size, with its title and border, as far as the program allows it.
    /// The upper left corner stays.
    pub fn resize_exactly(&mut self, id: u64, (width, height): (i32, i32)) {
        let Some(w) = self.win(id).filter(|w| w.place == Place::Free) else { return };
        let (min, max) = w.limits();
        let outer = w.outer(self.tab_height());
        let (width, height) = (width - (outer.size.w - w.rect.size.w), height - (outer.size.h - w.rect.size.h));
        let size = (width.clamp(min.w.max(80), max.w), height.clamp(min.h.max(40), max.h)).into();
        let r = Rect { size, ..w.rect };
        self.set_rect(id, r, true);
    }

    pub fn minimize(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        if w.minimized {
            return;
        }
        let (screen, desktop, tiled) = (w.screen.clone(), w.desktop, w.tiled());
        self.snapshot(id, Moment::WindowMinimize);
        if let Some(w) = self.win_mut(id) {
            w.minimized = true;
        }
        if tiled {
            self.untile(id);
            self.arrange(desktop, &screen);
        }
        if self.active == Some(id) {
            self.active = None;
            self.restyle(id);
            match self.recent(&screen) {
                Some(n) => self.focus(n),
                None => self.update_focus(),
            }
        }
        self.dirty = true;
        self.redraw_all();
    }

    /// Makes a window visible, wherever it is, and gives it the focus.
    pub fn bring(&mut self, id: u64) {
        let Some(w) = self.win(id) else { return };
        let (minimized, tiled) = (w.minimized, w.tiled());
        if !self.is_here(w) {
            match (w.hidden.clone(), w.desktop, w.screen.clone()) {
                (Some(h), _, s) => self.show_hidden(&h, &s, true),
                (None, d, s) => self.go_to_desktop(d, &s),
            }
        }
        if minimized {
            let now = self.now();
            let t = play(Moment::WindowMinimize, &self.set.animations, self.no_movement()).map(|p| Tween::new(now, p));
            if let Some(w) = self.win_mut(id) {
                w.minimized = false;
            }
            let from_icon = self.emerge(id);
            if let Some(w) = self.win_mut(id) {
                w.emerging = from_icon;
                w.opening = t.filter(|_| !from_icon);
            }
            if tiled {
                self.tile(id);
                if let Some((d, s)) = self.win(id).map(|w| (w.desktop, w.screen.clone())) {
                    self.arrange(d, &s);
                }
            }
            self.shown_desktop.clear();
        }
        self.focus(id);
        self.raise(id);
        self.dirty = true;
    }

    pub fn put_on_screen(&mut self, id: u64, name: &str) {
        let Some(new) = self.screen(name).map(|s| (s.rect, s.desktop)) else { return };
        let Some(w) = self.win(id) else { return };
        let (old_name, old_desktop, place) = (w.screen.clone(), w.desktop, w.place);
        if old_name == name {
            return;
        }
        let old_area = if self.screen(&old_name).is_some() { self.usable(&old_name) } else { new.0 };
        let area = self.usable(name);
        if place == Place::Tiled {
            self.untile(id);
        }
        // Keeps its place relative to the screen.
        let carry = |r: Rect| {
            let share = |v: i32, from: i32, size: i32| f64::from(v - from) / f64::from(size.max(1));
            let x = area.loc.x + (share(r.loc.x, old_area.loc.x, old_area.size.w) * f64::from(area.size.w)) as i32;
            let y = area.loc.y + (share(r.loc.y, old_area.loc.y, old_area.size.h) * f64::from(area.size.h)) as i32;
            keep_reachable(rect(x, y, r.size.w.min(area.size.w), r.size.h.min(area.size.h)), area)
        };
        if let Some(w) = self.win_mut(id) {
            w.screen = name.to_string();
            if w.hidden.is_none() {
                w.desktop = new.1;
            }
            w.back = w.back.map(carry);
        }
        let Some(r) = self.win(id).map(|w| w.rect) else { return };
        if place == Place::Tiled {
            self.tile(id);
            self.arrange(new.1, name);
        } else if place == Place::Free {
            self.set_rect(id, carry(r), true);
        }
        self.fit(id);
        self.arrange(old_desktop, &old_name);
        self.redraw_all();
        self.dirty = true;
    }

    pub fn put_on_desktop(&mut self, id: u64, desktop: u32) {
        let Some(w) = self.win(id) else { return };
        let (old, screen, tiled) = (w.desktop, w.screen.clone(), w.tiled());
        if old == desktop && w.hidden.is_none() {
            return;
        }
        if tiled {
            self.untile(id);
        }
        self.desktop_count = self.desktop_count.max(desktop);
        if let Some(w) = self.win_mut(id) {
            w.desktop = desktop;
            w.hidden = None;
        }
        let kind = self.arrangement_kind(desktop, false);
        if tiled && kind == LayoutKind::Floating {
            self.set_place(id, Place::Free);
        } else if kind != LayoutKind::Floating
            && matches!(self.win(id).map(|w| (w.place, w.parent)), Some((Place::Tiled | Place::Free, None)))
        {
            self.tile(id);
            self.restyle(id);
            self.tell_edges(id);
        }
        self.arrange(old, &screen);
        self.arrange(desktop, &screen);
        if self.active == Some(id) && !self.win(id).is_some_and(|w| self.is_visible(w)) {
            self.active = None;
            match self.recent(&screen) {
                Some(n) => self.focus(n),
                None => self.update_focus(),
            }
        }
        self.tidy_desktops();
        self.dirty = true;
        self.redraw_all();
    }

    /// The window beside the current one, for moving the focus.
    pub fn beside(&mut self, id: u64, dir: Dir) -> Option<u64> {
        let w = self.win(id)?;
        let from = w.rect;
        let others: Vec<(u64, Rect)> = self
            .windows
            .iter()
            .filter(|o| o.id != id && self.is_visible(o) && o.rule.focusable != Some(false))
            .map(|o| (o.id, o.rect))
            .collect();
        // Fullscreen and single windows all lie in the same place, so go by order instead.
        let key = (w.desktop, w.screen.clone());
        if w.tiled() && self.arrangements.get(&key).is_some_and(|a| a.kind == LayoutKind::Single) {
            let list = self.arrangements[&key].windows();
            let i = list.iter().position(|o| *o == id)?;
            let n = list.len();
            return Some(list[if matches!(dir, Dir::Left | Dir::Up) { (i + n - 1) % n } else { (i + 1) % n }]).filter(|o| *o != id);
        }
        let rects: Vec<Rect> = others.iter().map(|(_, r)| *r).collect();
        nearest(from, dir, &rects).map(|i| others[i].0)
    }

    /// From the last column of a strip on to the first, if that is wanted.
    pub fn around(&self, id: u64, dir: Dir) -> Option<u64> {
        let w = self.win(id).filter(|w| w.tiled())?;
        self.arrangements.get(&(w.desktop, w.screen.clone()))?.around(id, dir, &self.layout_settings(w.desktop))
    }

    pub fn swap_windows(&mut self, a: u64, b: u64) {
        let (Some(wa), Some(wb)) = (self.win(a), self.win(b)) else { return };
        let (d, s) = (wa.desktop, wa.screen.clone());
        if wa.tiled() && wb.tiled() && (wb.desktop, &wb.screen) == (d, &s) {
            if let Some(l) = self.arrangements.get_mut(&(d, s.clone())) {
                l.swap(a, b);
            }
            self.arrange(d, &s);
        } else if wa.place == Place::Free && wb.place == Place::Free {
            let (ra, rb) = (wa.rect, wb.rect);
            self.set_rect(a, rb, true);
            self.set_rect(b, ra, true);
        }
    }

    /// Brings windows back that ended up outside every screen.
    pub fn keep_windows_on_screens(&mut self) {
        let tab = self.tab_height();
        let ids: Vec<u64> = self.windows.iter().filter(|w| w.mapped && w.place == Place::Free && !w.fullscreen).map(|w| w.id).collect();
        for id in ids {
            let Some(w) = self.win(id) else { continue };
            if self.screen(&w.screen).is_none() {
                continue;
            }
            let r = w.inner(keep_reachable(w.outer(tab), self.usable(&w.screen)), tab);
            if r.loc != w.rect.loc
                && let Some(w) = self.win_mut(id)
            {
                w.rect.loc = r.loc;
            }
        }
    }

    // -- tabs

    pub fn join_tabs(&mut self, id: u64, with: u64) {
        let Some(other) = self.win(with) else { return };
        if id == with || self.win(id).is_none_or(|w| w.tabs.is_some() && w.tabs == other.tabs) {
            return;
        }
        let (place, rect, desktop, hidden, screen) = (other.place, other.rect, other.desktop, other.hidden.clone(), other.screen.clone());
        let set = other.tabs.unwrap_or(with);
        if self.tab_sets.get(&set).is_some_and(|t| t.locked) {
            return;
        }
        self.leave_tabs(id);
        self.untile(id);
        let t = self.tab_sets.entry(set).or_insert_with(|| Tabs { members: vec![with], current: with, locked: false, swallowed: false });
        let at = match self.set.tabs.place {
            TabPlace::AfterCurrent => t.members.iter().position(|m| *m == t.current).map_or(t.members.len(), |i| i + 1),
            TabPlace::Last => t.members.len(),
        };
        t.members.insert(at, id);
        for i in [id, with] {
            if let Some(w) = self.win_mut(i) {
                w.tabs = Some(set);
            }
        }
        if let Some(w) = self.win_mut(id) {
            (w.place, w.rect, w.desktop, w.hidden, w.screen, w.minimized) = (place, rect, desktop, hidden, screen, false);
        }
        self.show_tab(id);
        self.refresh_rules();
        self.arrange_all();
        self.focus(id);
    }

    pub fn leave_tabs(&mut self, id: u64) {
        let Some(set) = self.win(id).and_then(|w| w.tabs) else { return };
        let Some(t) = self.tab_sets.get_mut(&set) else { return };
        let i = t.members.iter().position(|m| *m == id).unwrap_or(0);
        t.members.retain(|m| *m != id);
        let next = t.members.get(i.min(t.members.len().saturating_sub(1))).copied();
        let was_current = t.current == id;
        if let Some(n) = next.filter(|_| was_current) {
            self.show_tab(n);
        }
        if let Some(w) = self.win_mut(id) {
            (w.tabs, w.swallowed) = (None, false);
        }
        if self.tab_sets.get(&set).is_some_and(|t| t.members.len() < 2) {
            for m in self.tab_sets.remove(&set).map(|t| t.members).unwrap_or_default() {
                if let Some(w) = self.win_mut(m) {
                    (w.tabs, w.swallowed) = (None, false);
                }
                self.restyle(m);
            }
        }
        self.dirty = true;
    }

    /// Shows a tab in the place of the current one.
    pub fn show_tab(&mut self, id: u64) {
        let Some(set) = self.win(id).and_then(|w| w.tabs) else { return };
        let Some(old) = self.tab_sets.get(&set).map(|t| t.current) else { return };
        let from = self.win(old).map(|w| (w.place, w.rect, w.desktop, w.screen.clone(), w.hidden.clone(), w.back));
        if let Some(t) = self.tab_sets.get_mut(&set) {
            t.current = id;
        }
        for a in self.arrangements.values_mut() {
            a.exchange(old, id);
        }
        if let (Some((place, r, desktop, screen, hidden, back)), Some(w)) = (from, self.win_mut(id))
            && old != id
        {
            (w.place, w.desktop, w.screen, w.hidden, w.back) = (place, desktop, screen, hidden, back);
            w.moving = None;
            self.set_rect(id, r, false);
        }
        self.dirty = true;
        self.redraw_all();
    }
}

impl Win {
    pub fn outer_of(&self, inner: Rect, tab_height: i32) -> Rect {
        let (b, head) = (self.style.border, self.head(tab_height));
        rect(inner.loc.x - b, inner.loc.y - head - b, inner.size.w + 2 * b, inner.size.h + head + 2 * b)
    }

    pub fn under(&self, p: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        // The program's picture can start left of its window, where it draws its own shadow.
        let origin = self.rect.loc - self.window.geometry().loc;
        self.window.surface_under(p - origin.to_f64(), WindowSurfaceType::ALL).map(|(s, l)| (s, (l + origin).to_f64()))
    }
}

/// Programs that come with the system.
pub fn is_ours(app: &str) -> bool {
    app.starts_with("org.iterum.")
}

pub fn dir_name(d: Dir) -> &'static str {
    match d {
        Dir::Left => "left",
        Dir::Right => "right",
        Dir::Up => "up",
        Dir::Down => "down",
    }
}
