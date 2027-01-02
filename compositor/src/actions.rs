// SPDX-License-Identifier: GPL-3.0-or-later
//! Carries out actions, whoever asked: a key, a gesture, a rule or a command.

use std::process::Command;
use std::time::Duration;

use iterum_components::action::Target;
use iterum_components::keys::{Step, step};
use iterum_components::{Action, Event, LayoutKind, Moment, Scope};
use iterum_ipc::{Do, Reply};
use iterum_schema::Choice;
use iterum_system::own_look;
use tracing::warn;

use crate::anim::{Slide, Tween, play};
use crate::geometry::{Dir, Zone};
use crate::layout::Arrangement;
use crate::rules::desktop_number;
use crate::state::State;
use crate::windows::Place;

#[derive(Clone, Debug)]
pub struct Doing {
    pub action: Action,
    pub to: String,
    pub app: String,
    pub run: String,
    pub amount: f64,
    pub window: Option<u64>,
    /// What comes after it, as in the file.
    pub then: Vec<String>,
}

impl Doing {
    pub fn just(action: Action, to: &str) -> Self {
        Self { action, to: to.into(), app: String::new(), run: String::new(), amount: 0.0, window: None, then: vec![] }
    }

    pub fn parse(d: &Do) -> Result<Self, String> {
        let action = Action::parse(&d.action).ok_or_else(|| {
            let hint =
                iterum_schema::closest(&d.action, Action::OPTIONS.iter().map(|o| o.value)).map(|c| format!(" Did you mean \"{c}\"?"));
            format!("There is no action \"{}\".{}", d.action, hint.unwrap_or_default())
        })?;
        let known = match action {
            Action::Move => Dir::parse(&d.to).is_some() || place_from(&d.to).is_some(),
            Action::Resize => Dir::parse(&d.to).is_some() || size_from(&d.to).is_some(),
            _ => true,
        };
        // Doing nothing without a word would leave people searching.
        if !known {
            return Err(format!("\"{}\" needs to know where to: {}.", d.action, action.to()));
        }
        Ok(Self { action, to: d.to.clone(), app: d.app.clone(), run: d.run.clone(), amount: d.amount, window: d.window, then: vec![] })
    }
}

/// The window switcher while its key is held.
#[derive(Clone, Debug)]
pub struct Switching {
    pub windows: Vec<u64>,
    pub at: usize,
    /// The modifiers that keep it open.
    pub held: crate::binds::Held,
}

impl State {
    pub fn act(&mut self, d: &Doing) {
        if !d.then.is_empty() {
            let before = self.active;
            self.act(&Doing { then: vec![], ..d.clone() });
            return self.next_step(d.then.clone(), d.action == Action::Open, before, 100);
        }
        if self.lock.active
            && d.action.target() == Target::Windows
            && !matches!(d.action, Action::ScreensOff | Action::KeyboardLayout | Action::None)
        {
            return;
        }
        match d.action.target() {
            Target::Start => match d.action {
                Action::Run => self.run(&d.run),
                _ => self.open_app(&d.app),
            },
            Target::Shell => match d.action {
                // Not the shell's business: these must work even if it has a fault.
                Action::Lock => self.start_lock(),
                Action::Sleep => self.sleep_now(),
                Action::PlainLook => self.plain_look(),
                Action::SwitchWindows | Action::SwitchApps | Action::SwitchAppWindows => self.switch(d.action, d.to != "previous"),
                // The shell does it with the clipboard, for programs that take text in no other way.
                Action::TypeText if self.type_text(&d.to) => {}
                _ => self.tell_shell(d),
            },
            Target::Windows => {
                let before = self.active;
                self.act_on_windows(d);
                if self.set.pointer.follow_focus && self.active != before {
                    self.pointer_to_window();
                }
            }
        }
    }

    /// Switches the user's CSS off. What is written in it stays as it is.
    fn plain_look(&mut self) {
        if let Err(e) = self.config.set("theme", "css", Some(iterum_schema::Value::Bool(false))) {
            tracing::error!("The CSS can't be switched off: {e}");
            return;
        }
        self.reload_config();
        self.tell_shell(&Doing::just(Action::PlainLook, ""));
    }

    /// Puts the pointer into the middle of the window in use, unless it is in there already.
    fn pointer_to_window(&mut self) {
        let Some(r) = self.active.and_then(|id| self.win(id)).map(|w| w.rect) else { return };
        let p = self.pointer.current_location();
        if !r.to_f64().contains(p) {
            self.warp((f64::from(r.loc.x) + f64::from(r.size.w) / 2.0, f64::from(r.loc.y) + f64::from(r.size.h) / 2.0).into());
        }
    }

    /// Does the rest of a shortcut. What follows "open" is meant for the window that it opens, so that is waited for,
    /// up to five seconds.
    fn next_step(&mut self, mut rest: Vec<String>, opened: bool, before: Option<u64>, tries: u32) {
        if rest.is_empty() {
            return;
        }
        if opened && self.active == before && tries > 0 {
            self.after(Duration::from_millis(50), move |s| s.next_step(rest, opened, before, tries - 1));
            return;
        }
        match step(&rest.remove(0)) {
            Ok(Step::Wait(n)) => {
                self.after(Duration::from_secs_f64(n), move |s| s.next_step(rest, false, None, 0));
            }
            Ok(Step::Do(b)) => {
                let before = self.active;
                self.act(&crate::input::doing(&b));
                // A moment for the menus and for the keys, which take their turn.
                self.after(Duration::from_millis(60), move |s| s.next_step(rest, b.action == Action::Open, before, 100));
            }
            // The rest was meant to follow this one.
            Err(e) => warn!("A shortcut stops here: {e}"),
        }
    }

    fn tell_shell(&mut self, d: &Doing) {
        let opens_menu = [
            Action::StartMenu,
            Action::AppGrid,
            Action::Search,
            Action::RunDialog,
            Action::ClipboardHistory,
            Action::PowerMenu,
            Action::LogOut,
            Action::SystemMenu,
            Action::WindowMenu,
            Action::EmojiPicker,
            Action::DisplayMode,
            Action::Customize,
            Action::DesktopMenu,
            Action::QuickSettings,
            Action::NotificationCenter,
            Action::Overview,
            Action::AppOverview,
        ];
        if opens_menu.contains(&d.action) && self.ipc.has_listeners() {
            self.keep_keys_for_menu();
        }
        let window = d.window.or(self.active);
        self.speeds.asked();
        self.ipc.tell_all(&Reply::Shell(Do {
            action: d.action.as_str().into(),
            to: d.to.clone(),
            app: d.app.clone(),
            run: d.run.clone(),
            amount: d.amount,
            window,
        }));
    }

    /// Starts a program by the name of its desktop entry.
    pub fn open_app(&mut self, app: &str) {
        // One with a look of its own is started in its own way.
        let own = own_look::line_of(app).and_then(|l| own_look::command(app, &l));
        self.spawn(own.unwrap_or_else(|| {
            let mut c = Command::new("gtk4-launch");
            c.arg(app);
            c
        }));
    }

    #[allow(clippy::too_many_lines)]
    fn act_on_windows(&mut self, d: &Doing) {
        use Action as A;
        let id = d.window.or(self.active);
        let to = d.to.as_str();
        let dir = Dir::parse(to);
        let step = if d.amount == 0.0 { 40 } else { d.amount.round() as i32 };
        let screen = id.and_then(|id| self.win(id)).map_or_else(|| self.active_screen_name(), |w| w.screen.clone());
        match d.action {
            A::Desktop => {
                if let Some(n) = self.find_desktop(to) {
                    let s = self.active_screen_name();
                    self.go_to_desktop(n, &s);
                }
            }
            A::NewDesktop => {
                self.desktop_count += 1;
                let (n, s) = (self.desktop_count, self.active_screen_name());
                self.go_to_desktop(n, &s);
            }
            A::CloseDesktop => self.close_desktop(),
            A::HiddenDesktop => self.toggle_hidden(if to.is_empty() { "hidden" } else { to }),
            A::FocusScreen => {
                if let Some(s) = self.find_screen(to, &self.active_screen_name()) {
                    self.focus_screen(&s);
                }
            }
            A::MoveDesktopToScreen => {
                if let Some(s) = self.find_screen(to, &screen) {
                    let n = self.current_desktop();
                    let ids: Vec<u64> =
                        self.windows.iter().filter(|w| w.desktop == n && w.screen == screen && w.hidden.is_none()).map(|w| w.id).collect();
                    for id in ids {
                        self.put_on_screen(id, &s);
                    }
                    self.focus_screen(&s);
                }
            }
            A::ShowDesktop => self.show_desktop(),
            A::Layout => self.change_layout(to),
            A::NextSplit => {
                if let (Some(dir), Some(a)) = (dir, self.layout_here()) {
                    a.split_next(dir);
                }
            }
            A::MainSize => {
                let s = self.set.layout.clone();
                if let Some(a) = self.layout_here() {
                    a.change_main_size(d.amount, &s);
                }
                self.arrange_here();
            }
            A::MainCount => {
                let s = self.set.layout.clone();
                if let Some(a) = self.layout_here() {
                    a.change_main_count(d.amount.round() as i32, &s);
                }
                self.arrange_here();
            }
            A::KeyboardLayout => self.next_layout(to),
            A::Zoom => {
                let by = if d.amount == 0.0 { self.set.pointer.zoom_step } else { d.amount };
                self.zoom = match to {
                    "in" => (self.zoom + by).min(10.0),
                    "out" => (self.zoom - by).max(1.0),
                    _ => 1.0,
                };
                self.redraw_all();
            }
            A::ScreensOff => self.screens_off(true),
            A::Mode => {
                self.binds.mode = to.into();
                self.dirty = true;
            }
            A::SendKeys => self.send_keys(to),
            A::ReloadConfig => self.reload_config(),
            A::HideOthers => {
                let ids: Vec<u64> = self.windows.iter().filter(|w| Some(w.id) != id && self.is_visible(w)).map(|w| w.id).collect();
                for i in ids {
                    self.minimize(i);
                }
            }
            A::Focus => {
                let target = match to {
                    "last" => self.windows.iter().filter(|w| Some(w.id) != self.active && w.mapped).max_by_key(|w| w.used).map(|w| w.id),
                    "urgent" => self.windows.iter().find(|w| w.urgent).map(|w| w.id),
                    "next" | "previous" => self.cycle(to == "next"),
                    _ => match (id, dir) {
                        (Some(id), Some(dir)) => {
                            let hit = self.beside(id, dir).or_else(|| self.around(id, dir));
                            if hit.is_none()
                                && let Some(s) = self.find_screen(to, &screen)
                            {
                                self.focus_screen(&s);
                            }
                            hit
                        }
                        (None, Some(_)) => self.recent(&screen),
                        // A window by number, or by program name.
                        _ => d
                            .window
                            .or_else(|| to.parse().ok().filter(|n| self.win(*n).is_some()))
                            .or_else(|| self.windows.iter().rev().find(|w| crate::rules::matches(to, &w.app)).map(|w| w.id)),
                    },
                };
                if let Some(t) = target {
                    self.bring(t);
                }
            }
            _ => {
                let Some(id) = id else { return };
                self.act_on_window(d, id, dir, step);
            }
        }
    }

    fn act_on_window(&mut self, d: &Doing, id: u64, dir: Option<Dir>, step: i32) {
        use Action as A;
        let to = d.to.as_str();
        let Some(w) = self.win(id) else { return };
        let (app, screen, pid) = (w.app.clone(), w.screen.clone(), w.pid);
        match d.action {
            A::Close => w.toplevel().send_close(),
            A::QuitApp => {
                for w in self.windows.iter().filter(|w| w.app == app) {
                    w.toplevel().send_close();
                }
            }
            A::ForceQuit => {
                // Never the helper that shows all X11 windows.
                if let Some(pid) = pid.filter(|p| *p > 1 && !w.x11)
                    && let Some(pid) = smithay::reexports::rustix::process::Pid::from_raw(pid)
                {
                    let _ = smithay::reexports::rustix::process::kill_process(pid, smithay::reexports::rustix::process::Signal::KILL);
                } else {
                    w.toplevel().send_close();
                }
            }
            A::Minimize => self.minimize(id),
            A::HideApp => {
                let ids: Vec<u64> = self.windows.iter().filter(|w| w.app == app).map(|w| w.id).collect();
                for i in ids {
                    self.minimize(i);
                }
            }
            A::Maximize => self.toggle_maximize(id),
            A::Restore => {
                self.set_fullscreen(id, false, None);
                self.set_place(id, Place::Free);
            }
            A::Fullscreen => {
                let on = !w.fullscreen;
                self.set_fullscreen(id, on, None);
            }
            A::Snap => match (dir, Zone::parse(to)) {
                (Some(dir), _) => self.snap_arrow(id, dir),
                // In a layout there are no halves, only a place further on.
                _ if w.tiled() && matches!(to, "left-half" | "right-half") => {
                    self.snap_arrow(id, if to == "left-half" { Dir::Left } else { Dir::Right });
                }
                // Nothing is offered for the other half: that would take the keyboard from whoever goes on at once.
                (None, Some(z)) => self.set_place(id, Place::Snapped(z)),
                _ => {}
            },
            A::Center => {
                if w.place == Place::Free {
                    let (tab, area) = (self.tab_height(), self.usable(&screen));
                    let o = w.outer(tab);
                    let mut r = w.rect;
                    r.loc.x += area.loc.x + (area.size.w - o.size.w) / 2 - o.loc.x;
                    r.loc.y += area.loc.y + (area.size.h - o.size.h) / 2 - o.loc.y;
                    self.set_rect(id, r, true);
                }
            }
            A::ToggleFloating => {
                let place = if w.tiled() { Place::Free } else { Place::Tiled };
                self.set_place(id, place);
            }
            A::AlwaysOnTop => {
                if let Some(w) = self.win_mut(id) {
                    w.on_top = !w.on_top;
                }
                self.raise(id);
                self.dirty = true;
            }
            A::AllDesktops => {
                if let Some(w) = self.win_mut(id) {
                    w.everywhere = !w.everywhere;
                }
                self.dirty = true;
                self.redraw_all();
            }
            A::Move => {
                if let Some(dir) = dir {
                    self.move_in(id, dir, step);
                } else if let Some(at) = place_from(to) {
                    self.move_exactly(id, at);
                }
            }
            A::Resize => {
                if let Some(dir) = dir {
                    self.resize_in(id, dir, step);
                } else if let Some(size) = size_from(to) {
                    self.resize_exactly(id, size);
                }
            }
            A::Swap => {
                let other = match dir {
                    Some(d) => self.beside(id, d),
                    None => self.cycle(to != "previous"),
                };
                if let Some(o) = other {
                    self.swap_windows(id, o);
                }
            }
            A::DragMove => self.start_move(id, false),
            A::DragResize => self.start_resize_nearest(id),
            A::MoveToDesktop | A::SendToDesktop => {
                if let Some(n) = self.find_desktop(to) {
                    self.put_on_desktop(id, n);
                    if d.action == A::MoveToDesktop {
                        self.go_to_desktop(n, &screen);
                        self.focus(id);
                    }
                }
            }
            A::MoveToHiddenDesktop => {
                let name = if to.is_empty() { "hidden" } else { to };
                self.set_place(id, Place::Free);
                if let Some(w) = self.win_mut(id) {
                    w.hidden = Some(name.into());
                }
                self.size_hidden(id);
                if self.active == Some(id) && !self.win(id).is_some_and(|w| self.is_visible(w)) {
                    self.active = None;
                    match self.recent(&screen) {
                        Some(n) => self.focus(n),
                        None => self.update_focus(),
                    }
                }
                self.dirty = true;
                self.redraw_all();
            }
            A::MoveToScreen => {
                if let Some(s) = self.find_screen(to, &screen) {
                    self.put_on_screen(id, &s);
                    self.focus(id);
                }
            }
            A::ToggleSplit => {
                if let Some(a) = self.layout_here() {
                    a.toggle_split(id);
                }
                self.arrange_here();
            }
            A::MakeMain => {
                if let Some(a) = self.layout_here() {
                    a.make_main(id);
                }
                self.arrange_here();
            }
            A::ColumnWidth => {
                let settings = self.layout_settings(w.desktop);
                if let Some(a) = self.layout_here() {
                    match to {
                        "next" | "previous" => a.next_width(id, to == "previous", &settings),
                        _ => a.column_width(id, d.amount),
                    }
                }
                self.arrange_here();
            }
            A::ToggleTabs => {
                if w.tabs.is_some() {
                    self.leave_tabs(id);
                    if let Some(k) = self.win(id).map(|w| w.desktop).filter(|k| self.arrangement_kind(*k, false) != LayoutKind::Floating) {
                        self.tile(id);
                        self.arrange(k, &screen);
                    }
                    self.focus(id);
                } else {
                    // With the window beside it, or the one used before.
                    let other = [Dir::Left, Dir::Up, Dir::Right, Dir::Down].into_iter().find_map(|d| self.beside(id, d));
                    if let Some(o) = other {
                        self.join_tabs(id, o);
                    }
                }
            }
            A::NextTab | A::PreviousTab => {
                if let Some(t) = w.tabs.and_then(|t| self.tab_sets.get(&t)) {
                    let (n, i) = (t.members.len(), t.members.iter().position(|m| *m == t.current).unwrap_or(0));
                    let next = t.members[if d.action == A::NextTab { (i + 1) % n } else { (i + n - 1) % n }];
                    self.focus(next);
                }
            }
            A::MoveIntoTabs => {
                if let Some(o) = dir.and_then(|d| self.beside(id, d)) {
                    self.join_tabs(id, o);
                }
            }
            A::MoveOutOfTabs => {
                let others = w.tabs.and_then(|t| self.tab_sets.get(&t)).map(|t| t.members.clone()).unwrap_or_default();
                self.leave_tabs(id);
                let stays = others.into_iter().find(|o| *o != id && self.win(*o).is_some_and(|w| self.is_visible(w)));
                self.focus(stays.filter(|_| !self.set.tabs.focus_taken_out).unwrap_or(id));
            }
            A::LockTabs => {
                if let Some(t) = w.tabs.and_then(|t| self.tab_sets.get_mut(&t)) {
                    t.locked = !t.locked;
                }
                self.redraw_all();
            }
            _ => warn!("{} is not something for a window", d.action.as_str()),
        }
    }

    fn layout_here(&mut self) -> Option<&mut Arrangement> {
        let key = (self.current_desktop(), self.active_screen_name());
        self.arrangements.get_mut(&key)
    }

    fn arrange_here(&mut self) {
        let (d, s) = (self.current_desktop(), self.active_screen_name());
        self.arrange(d, &s);
    }

    /// The next window on this desktop, in a fixed order.
    fn cycle(&self, forward: bool) -> Option<u64> {
        let screen = self.active_screen_name();
        let mut ids: Vec<u64> = self
            .windows
            .iter()
            .filter(|w| w.screen == screen && self.is_visible(w) && w.rule.focusable != Some(false))
            .map(|w| w.id)
            .collect();
        ids.sort_unstable();
        let i = self.active.and_then(|a| ids.iter().position(|i| *i == a))?;
        let n = ids.len();
        Some(ids[if forward { (i + 1) % n } else { (i + n - 1) % n }])
    }

    // -- desktops

    pub fn desktop_name(&self, n: u32) -> String {
        self.set.desktops.names.get(n.saturating_sub(1) as usize).cloned().unwrap_or_default()
    }

    pub fn find_desktop(&self, to: &str) -> Option<u32> {
        desktop_number(to, self.current_desktop(), self.last_desktop, self.desktop_count, &self.set.desktops)
    }

    pub fn last_used_desktop(&self) -> u32 {
        let windows = self.windows.iter().filter(|w| w.hidden.is_none()).map(|w| w.desktop);
        windows.chain(self.screens.iter().map(|s| s.desktop)).max().unwrap_or(1)
    }

    /// Which way the desktop goes that makes room for another one.
    pub fn way_to(&self, now: u32, n: u32) -> i32 {
        let way = if n > now { 1 } else { -1 };
        // From the last one on to the first, or back from the first to the last.
        let around = self.set.desktops.go_around && self.desktop_count > 2 && now.abs_diff(n) == self.desktop_count - 1;
        if around { -way } else { way }
    }

    pub fn go_to_desktop(&mut self, wanted: u32, screen: &str) {
        let now = self.screen(screen).map_or(1, |s| s.desktop);
        let mut n = wanted;
        if n == now {
            if !self.set.desktops.back_and_forth || self.last_desktop == now {
                return;
            }
            n = self.last_desktop;
        }
        self.last_desktop = now;
        self.desktop_count = self.desktop_count.max(n);
        // A desktop that belongs to one screen is shown there.
        let home = self.desktop_rule(n).screen.filter(|s| self.screen(s).is_some());
        let way = self.way_to(now, n);
        let time = self.now();
        let t = play(Moment::Desktop, &self.set.animations, self.no_movement()).map(|p| Tween::new(time, p));
        for s in &mut self.screens {
            // All screens change together, as in Windows, unless a desktop has its own screen.
            if home.as_ref().is_none_or(|h| *h == s.name) && s.desktop != n {
                s.slide = t.map(|t| Slide { other: s.desktop, way, style: t.play().style, from: 0.0, tween: Some(t) });
                s.desktop = n;
                if self.set.desktops.close_hidden {
                    s.hidden = None;
                }
            }
        }
        let screen = home.unwrap_or_else(|| screen.to_string());
        self.active = None;
        match self.recent(&screen) {
            Some(id) => self.focus(id),
            None => self.update_focus(),
        }
        let empty = !self.windows.iter().any(|w| w.desktop == n && w.hidden.is_none());
        if let Some(c) = self.desktop_rule(n).when_empty.filter(|c| empty && !c.is_empty()) {
            self.run(&c);
        }
        self.tidy_desktops();
        self.dirty = true;
        self.happened(Event::DesktopChange, None);
        self.redraw_all();
    }

    fn close_desktop(&mut self) {
        let n = self.current_desktop();
        if self.desktop_count <= 1 {
            return;
        }
        let target = if n > 1 { n - 1 } else { 1 };
        for w in &mut self.windows {
            // The windows of this one move over, and later desktops move up.
            if w.desktop == n {
                w.desktop = target;
            } else if w.desktop > n {
                w.desktop -= 1;
            }
        }
        let old = std::mem::take(&mut self.arrangements);
        for ((d, s), mut a) in old {
            if d == n {
                for id in a.windows().to_vec() {
                    a.remove(id);
                }
            } else {
                self.arrangements.insert((if d > n { d - 1 } else { d }, s), a);
            }
        }
        for s in &mut self.screens {
            if s.desktop == n {
                s.desktop = target;
            } else if s.desktop > n {
                s.desktop -= 1;
            }
        }
        self.desktop_count -= 1;
        self.last_desktop = self.last_desktop.min(self.desktop_count);
        let lost: Vec<u64> =
            self.windows.iter().filter(|w| w.tiled() && !self.arrangements.values().any(|a| a.contains(w.id))).map(|w| w.id).collect();
        for id in lost {
            self.tile(id);
        }
        self.arrange_all();
        self.active = None;
        match self.recent(&self.active_screen_name()) {
            Some(id) => self.focus(id),
            None => self.update_focus(),
        }
        self.dirty = true;
        self.redraw_all();
    }

    /// With automatic desktops: there is always one empty desktop at the end, and no others.
    pub fn tidy_desktops(&mut self) {
        if self.set.desktops.automatic {
            self.desktop_count = self.last_used_desktop().max(self.set.desktops.count);
        }
    }

    pub fn focus_screen(&mut self, name: &str) {
        if let Some(id) = self.windows.iter().filter(|w| w.screen == name && self.is_visible(w)).max_by_key(|w| w.used).map(|w| w.id) {
            self.focus(id);
        } else {
            self.active = None;
            self.update_focus();
        }
        if let Some(s) = self.screen(name) {
            let middle = s.rect.loc + s.rect.size.downscale(2);
            if !s.rect.to_f64().contains(self.pointer.current_location()) {
                self.warp(middle.to_f64());
            }
        }
        self.dirty = true;
    }

    pub fn toggle_hidden(&mut self, name: &str) {
        let screen = self.active_screen_name();
        let open = self.screen(&screen).is_some_and(|s| s.hidden.as_deref() == Some(name));
        self.show_hidden(name, &screen, !open);
    }

    pub fn show_hidden(&mut self, name: &str, screen: &str, on: bool) {
        let now = self.now();
        let t = play(Moment::HiddenDesktop, &self.set.animations, self.no_movement()).map(|p| Tween::new(now, p));
        for s in &mut self.screens {
            if s.name == screen {
                s.hidden_slide = t.map(|t| (name.to_string(), on, t));
                s.hidden = on.then(|| name.to_string());
            } else if s.hidden.as_deref() == Some(name) {
                s.hidden = None;
            }
        }
        // Its windows come to this screen.
        let ids: Vec<u64> = self.windows.iter().filter(|w| w.hidden.as_deref() == Some(name) && w.screen != screen).map(|w| w.id).collect();
        for id in ids.into_iter().filter(|_| on) {
            self.put_on_screen(id, screen);
        }
        self.active = None;
        match self.recent(screen) {
            Some(id) => self.focus(id),
            None => self.update_focus(),
        }
        self.dirty = true;
        self.redraw_all();
    }

    fn show_desktop(&mut self) {
        let visible: Vec<u64> = self.windows.iter().filter(|w| self.is_visible(w)).map(|w| w.id).collect();
        if visible.is_empty() {
            for id in std::mem::take(&mut self.shown_desktop) {
                if self.win(id).is_some_and(|w| w.minimized) {
                    let keep = std::mem::take(&mut self.shown_desktop);
                    self.bring(id);
                    self.shown_desktop = keep;
                }
            }
        } else {
            for id in &visible {
                self.minimize(*id);
            }
            self.shown_desktop = visible;
        }
    }

    fn change_layout(&mut self, to: &str) {
        let (desktop, screen) = (self.current_desktop(), self.active_screen_name());
        let now = self.arrangement_kind(desktop, false);
        let order = [LayoutKind::Floating, LayoutKind::Dwindle, LayoutKind::Master, LayoutKind::Scrolling, LayoutKind::Single];
        let kind = if to == "next" || to.is_empty() {
            let i = order.iter().position(|k| *k == now).unwrap_or(0);
            order[(i + 1) % order.len()]
        } else {
            match LayoutKind::parse(to) {
                Some(k) => k,
                None => return,
            }
        };
        let screens: Vec<String> = self.screens.iter().map(|s| s.name.clone()).collect();
        for s in screens {
            self.set_layout(desktop, &s, kind);
        }
        self.arrange(desktop, &screen);
        self.dirty = true;
    }

    fn set_layout(&mut self, desktop: u32, screen: &str, kind: LayoutKind) {
        let key = (desktop, screen.to_string());
        self.arrangements.entry(key).or_insert_with(|| Arrangement::new(kind)).kind = kind;
        let ids: Vec<(u64, Place)> = self
            .windows
            .iter()
            .filter(|w| w.desktop == desktop && w.screen == screen && w.hidden.is_none() && !w.minimized && self.is_current_tab(w))
            .map(|w| (w.id, w.place))
            .collect();
        for (id, place) in ids {
            let keep = self.win(id).is_some_and(|w| w.rule.floating == Some(true) || w.parent.is_some());
            match (kind == LayoutKind::Floating, place) {
                (true, Place::Tiled) => self.set_place(id, Place::Free),
                (false, Place::Free | Place::Snapped(_) | Place::Maximized) if !keep => self.set_place(id, Place::Tiled),
                _ => {}
            }
        }
        self.arrange(desktop, screen);
    }

    /// The usual layout changed in the settings.
    pub fn apply_layouts(&mut self, old: LayoutKind) {
        let screens: Vec<String> = self.screens.iter().map(|s| s.name.clone()).collect();
        for n in 1..=self.desktop_count {
            let wanted = self.desktop_rule(n).layout.unwrap_or(self.set.tiling.layout);
            for s in &screens {
                let now = self.arrangements.get(&(n, s.clone())).map_or(old, |a| a.kind);
                if now != wanted {
                    self.set_layout(n, s, wanted);
                }
            }
        }
    }

    // -- the window switcher

    fn switch(&mut self, action: Action, forward: bool) {
        if let Some(s) = &mut self.switcher {
            let n = s.windows.len();
            s.at = if forward { (s.at + 1) % n } else { (s.at + n - 1) % n };
            self.tell_switcher();
            return;
        }
        let app = self.active.and_then(|id| self.win(id)).map(|w| w.app.clone());
        let set = &self.set.switcher;
        let screen_desktop = self.current_desktop();
        let mut list: Vec<&crate::windows::Win> = self
            .windows
            .iter()
            .filter(|w| w.mapped && w.hidden.is_none() && self.is_current_tab(w) && w.rule.focusable != Some(false) && w.parent.is_none())
            .filter(|w| (set.minimized || !w.minimized) && (set.scope == Scope::AllDesktops || w.everywhere || w.desktop == screen_desktop))
            .filter(|w| action != Action::SwitchAppWindows || Some(&w.app) == app.as_ref())
            .collect();
        list.sort_by_key(|w| std::cmp::Reverse(w.used));
        if action == Action::SwitchApps {
            let mut seen = Vec::new();
            list.retain(|w| {
                let new = !seen.contains(&w.app);
                seen.push(w.app.clone());
                new
            });
        }
        let windows: Vec<u64> = list.iter().map(|w| w.id).collect();
        if windows.is_empty() {
            return;
        }
        // The first one is the current window, so start with the one before it.
        let at = match (forward, self.active == Some(windows[0])) {
            (true, true) => 1 % windows.len(),
            (true, false) => 0,
            (false, _) => windows.len() - 1,
        };
        let held = self.input.held;
        self.switcher = Some(Switching { windows, at, held });
        if held == [false; 4] {
            // Asked by a command or gesture: nothing is held, so switch at once.
            self.finish_switch(true);
        } else {
            self.tell_switcher();
        }
    }

    fn tell_switcher(&mut self) {
        if let Some(s) = &self.switcher {
            self.ipc.tell_all(&Reply::Switcher { windows: s.windows.clone(), selected: s.windows[s.at] });
        }
    }

    pub fn select_in_switcher(&mut self, id: u64) {
        if let Some(s) = &mut self.switcher
            && let Some(i) = s.windows.iter().position(|w| *w == id)
        {
            s.at = i;
            self.tell_switcher();
        }
    }

    pub fn finish_switch(&mut self, choose: bool) {
        let Some(s) = self.switcher.take() else { return };
        self.ipc.tell_all(&Reply::SwitcherEnd);
        if choose && self.win(s.windows[s.at]).is_some() {
            self.bring(s.windows[s.at]);
        }
    }
}
/// A size as people write it, such as `800x600`.
pub fn size_from(text: &str) -> Option<(i32, i32)> {
    let (w, h) = text.split_once(['x', '×'])?;
    let part = |t: &str| t.trim().parse::<i32>().ok().filter(|n| (1..=20_000).contains(n));
    Some((part(w)?, part(h)?))
}

/// `240,120`: from the left and from the top.
pub fn place_from(text: &str) -> Option<(i32, i32)> {
    let (x, y) = text.split_once(',')?;
    let part = |t: &str| t.trim().parse::<i32>().ok().filter(|n| (-20_000..=20_000).contains(n));
    Some((part(x)?, part(y)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_understood_is_said() {
        let say = |action: &str, to: &str| Doing::parse(&Do { action: action.into(), to: to.into(), ..Do::default() });
        for (action, to) in
            [("move", "left"), ("move", "240,120"), ("move", "-5, 7"), ("resize", "800x600"), ("resize", "up"), ("close", "")]
        {
            assert!(say(action, to).is_ok(), "{action} {to}");
        }
        for (action, to) in [("move", ""), ("move", "240"), ("move", "a,b"), ("resize", "big"), ("resize", "240,120")] {
            assert!(say(action, to).unwrap_err().contains("left, right, up, down"), "{action} {to}");
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(size_from("800x600"), Some((800, 600)));
        assert_eq!(size_from(" 1024 × 768 "), Some((1024, 768)));
        for bad in ["", "left", "800", "800x", "0x5", "-3x9", "99999x9"] {
            assert_eq!(size_from(bad), None, "{bad}");
        }
    }
}
