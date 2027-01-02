// SPDX-License-Identifier: GPL-3.0-or-later
//! Screens: where they are, how large, and what they show.

use std::time::Duration;

use iterum_components::{Rotation, Screen as ScreenSettings};
use smithay::desktop::layer_map_for_output;
use smithay::output::{Mode, Output, Scale};
use smithay::reexports::calloop::RegistrationToken;
use smithay::reexports::wayland_server::backend::GlobalId;
use smithay::utils::{Logical, Point, Transform};
use tracing::info;

use crate::anim::{Slide, Tween};
use crate::geometry::{Dir, Rect, nearest, rect};
use crate::state::State;

/// When the next picture is drawn. A screen where nothing changes is never drawn.
#[derive(Debug, Default)]
pub enum Redraw {
    #[default]
    Idle,
    /// Something changed. Draw at the end of this round of events.
    Queued,
    /// A picture is on its way to the screen. `again` if more has changed since.
    Waiting { again: bool },
    /// Nothing visible changed, but programs wait to hear that a frame has passed.
    Timer { token: Option<RegistrationToken>, again: bool },
}

pub struct Screen {
    pub output: Output,
    pub name: String,
    pub rect: Rect,
    pub desktop: u32,
    /// The hidden desktop that lies over this screen now.
    pub hidden: Option<String>,
    pub redraw: Redraw,
    /// The desktop that is sliding away, or held by fingers on the touchpad.
    pub slide: Option<Slide>,
    /// The hidden desktop sliding in, or out when false.
    pub hidden_slide: Option<(String, bool, Tween)>,
    /// What programs see of it. Without it they don't know the screen.
    global: GlobalId,
}

impl Screen {
    pub fn refresh(&self) -> Duration {
        let mhz = self.output.current_mode().map_or(60_000, |m| m.refresh.max(1000));
        Duration::from_secs_f64(1000.0 / f64::from(mhz))
    }

    pub fn scale(&self) -> f64 {
        self.output.current_scale().fractional_scale()
    }

    /// Maker and model, which stay the same whichever socket is used.
    pub fn description(&self) -> String {
        description(&self.output)
    }
}

pub fn description(o: &Output) -> String {
    let p = o.physical_properties();
    format!("{} {}", p.make, p.model).trim().to_string()
}

/// The one of a laptop.
fn is_built_in(name: &str) -> bool {
    ["eDP", "LVDS", "DSI", "window"].iter().any(|k| name.starts_with(k))
}

/// Which screens are used. When the settings switch all of them off, the first stays on: with a closed
/// lid and an unplugged cable there would be no way back.
fn in_use(wanted: &[bool]) -> Vec<bool> {
    let any = wanted.iter().any(|w| *w);
    wanted.iter().enumerate().map(|(i, w)| *w || (!any && i == 0)).collect()
}

/// A size that makes text about as large as on a normal screen.
pub fn usual_scale(width_px: i32, width_mm: i32) -> f64 {
    if width_mm < 100 {
        return 1.0;
    }
    let dpi = f64::from(width_px) / (f64::from(width_mm) / 25.4);
    // Laptops are looked at from closer, so they need less than their density suggests.
    let wanted = if width_mm < 400 { dpi / 130.0 } else { dpi / 105.0 };
    ((wanted * 4.0).round() / 4.0).clamp(1.0, 3.0)
}

pub fn transform(r: Rotation) -> Transform {
    match r {
        Rotation::Normal => Transform::Normal,
        Rotation::Left => Transform::_90,
        Rotation::Half => Transform::_180,
        Rotation::Right => Transform::_270,
        Rotation::Flipped => Transform::Flipped,
    }
}

/// The mode for "best", "1920x1080" or "1920x1080@144".
pub fn pick_mode(wanted: &str, modes: &[Mode], preferred: Option<Mode>) -> Option<Mode> {
    let best = || {
        // The screen's own size, at its highest speed.
        let size = preferred.or_else(|| modes.iter().copied().max_by_key(|m| i64::from(m.size.w) * i64::from(m.size.h))).map(|m| m.size)?;
        modes.iter().copied().filter(|m| m.size == size).max_by_key(|m| m.refresh)
    };
    let (size, rate) = wanted.split_once('@').map_or((wanted, None), |(s, r)| (s, r.trim_end_matches("Hz").parse::<f64>().ok()));
    let Some((w, h)) = size.split_once('x').and_then(|(w, h)| Some((w.trim().parse::<i32>().ok()?, h.trim().parse::<i32>().ok()?))) else {
        return best();
    };
    let same = modes.iter().copied().filter(|m| m.size.w == w && m.size.h == h);
    match rate {
        Some(r) => same.min_by_key(|m| (m.refresh - (r * 1000.0) as i32).abs()),
        None => same.max_by_key(|m| m.refresh),
    }
    .or_else(best)
}

impl State {
    pub fn screen(&self, name: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.name == name)
    }

    pub fn screen_mut(&mut self, name: &str) -> Option<&mut Screen> {
        self.screens.iter_mut().find(|s| s.name == name)
    }

    pub fn screen_of(&self, output: &Output) -> Option<&Screen> {
        self.screens.iter().find(|s| s.output == *output)
    }

    pub fn screen_at(&self, p: Point<f64, Logical>) -> Option<&Screen> {
        self.screens.iter().find(|s| s.rect.to_f64().contains(p))
    }

    /// The screen being used: the one with the current window, or the pointer.
    pub fn active_screen_name(&self) -> String {
        let pointer = || self.screen_at(self.pointer.current_location()).or(self.screens.first()).map(|s| s.name.clone());
        let window = self.active.and_then(|id| self.win(id)).filter(|w| self.is_visible(w)).map(|w| w.screen.clone());
        window.or_else(pointer).unwrap_or_default()
    }

    pub fn current_desktop(&self) -> u32 {
        self.screen(&self.active_screen_name()).map_or(1, |s| s.desktop)
    }

    pub fn main_screen_name(&self) -> String {
        let main = self.screens.iter().find(|s| self.screen_settings(s).main);
        main.or(self.screens.first()).map(|s| s.name.clone()).unwrap_or_default()
    }

    pub fn screen_settings(&self, s: &Screen) -> ScreenSettings {
        self.settings_for(&s.name, &s.description())
    }

    pub fn settings_for(&self, name: &str, description: &str) -> ScreenSettings {
        let all = &self.set.screens.screens;
        let own = all
            .iter()
            .find(|c| c.name == name || (!description.is_empty() && crate::rules::matches(&c.name, description) && c.name != "*"));
        own.or_else(|| all.iter().find(|c| c.name == "*")).cloned().unwrap_or_default()
    }

    /// Whether a screen should follow the speed of games and videos now.
    pub fn follows_programs(&self, name: &str) -> bool {
        use iterum_components::VariableRefresh;
        let Some(s) = self.screen(name) else { return false };
        match self.screen_settings(s).variable_refresh {
            VariableRefresh::Off => false,
            VariableRefresh::On => true,
            VariableRefresh::Fullscreen => self.fullscreen_on(name).is_some(),
        }
    }

    /// The part of a screen that panels leave free.
    pub fn usable(&self, name: &str) -> Rect {
        let Some(s) = self.screen(name) else { return rect(0, 0, 1280, 720) };
        let set = self.screen_settings(s);
        let mut r = layer_map_for_output(&s.output).non_exclusive_zone();
        let (l, t) = (set.reserve_left as i32, set.reserve_top as i32);
        r = rect(r.loc.x + l, r.loc.y + t, r.size.w - l - set.reserve_right as i32, r.size.h - t - set.reserve_bottom as i32);
        let r = rect(r.loc.x + s.rect.loc.x, r.loc.y + s.rect.loc.y, r.size.w.max(100), r.size.h.max(100));
        self.frame_inside(name).and_then(|f| f.intersection(r)).unwrap_or(r)
    }

    /// A screen was plugged in.
    pub fn add_screen(&mut self, output: Output) {
        info!("Screen {} ({})", output.name(), description(&output));
        // It joins the others if the settings want it on.
        self.screens_off.push(output);
        self.apply_screens();
        self.happened(iterum_components::Event::ScreenConnect, None);
    }

    /// A screen was unplugged.
    pub fn remove_screen(&mut self, output: &Output) {
        info!("Screen {} is gone", output.name());
        let was_used = self.leave(output);
        self.screens_off.retain(|o| o != output);
        self.apply_screens();
        if was_used {
            self.send_away(&output.name());
        }
        self.happened(iterum_components::Event::ScreenDisconnect, None);
    }

    /// The desktop spreads to this screen.
    fn join(&mut self, output: Output) {
        let name = output.name();
        let main = self.screens.first().map_or(1, |s| s.desktop);
        // A desktop rule can tie a desktop to this screen.
        let own = self.set.rules.desktops.iter().find(|r| r.screen.as_deref() == Some(&name)).and_then(|r| self.find_desktop(&r.desktop));
        let global = output.create_global::<Self>(&self.dh);
        self.screens.push(Screen {
            output,
            name,
            rect: rect(0, 0, 1, 1),
            desktop: own.unwrap_or(main),
            hidden: None,
            redraw: Redraw::Idle,
            slide: None,
            hidden_slide: None,
            global,
        });
        // Always in the same order, whichever was plugged in or switched on first.
        self.screens.sort_by_key(|s| (!is_built_in(&s.name), s.name.clone()));
    }

    /// The desktop leaves this screen. Its windows are still on it: `send_away` brings them to another.
    fn leave(&mut self, output: &Output) -> bool {
        let Some(i) = self.screens.iter().position(|s| s.output == *output) else { return false };
        let gone = self.screens.remove(i);
        for l in layer_map_for_output(output).layers() {
            l.layer_surface().send_close();
        }
        output.leave_all();
        self.dh.remove_global::<Self>(gone.global);
        self.arrangements.retain(|(_, s), _| *s != gone.name);
        true
    }

    fn send_away(&mut self, gone: &str) {
        let target = self.main_screen_name();
        let lost: Vec<u64> = self.windows.iter().filter(|w| w.screen == gone).map(|w| w.id).collect();
        for id in lost {
            if let Some(w) = self.win_mut(id) {
                w.home_screen.get_or_insert_with(|| gone.to_string());
            }
            if !target.is_empty() {
                self.put_on_screen(id, &target);
            }
        }
    }

    /// Windows that were on this screen before go back to it.
    fn bring_home(&mut self, name: &str) {
        let back: Vec<u64> = self.windows.iter().filter(|w| w.home_screen.as_deref() == Some(name)).map(|w| w.id).collect();
        for id in back {
            self.put_on_screen(id, name);
            if let Some(w) = self.win_mut(id) {
                w.home_screen = None;
            }
        }
    }

    /// Switches screens on and off as the settings say. Returns those that joined and those that left.
    fn switch_screens(&mut self) -> (Vec<String>, Vec<String>) {
        let all: Vec<Output> = self.screens.iter().map(|s| s.output.clone()).chain(self.screens_off.iter().cloned()).collect();
        let wanted: Vec<bool> = all.iter().map(|o| self.settings_for(&o.name(), &description(o)).enabled).collect();
        let (mut joined, mut left) = (vec![], vec![]);
        for (o, on) in all.iter().zip(in_use(&wanted)) {
            if on && self.screens_off.contains(o) {
                self.screens_off.retain(|x| x != o);
                self.join(o.clone());
                joined.push(o.name());
            } else if !on && self.leave(o) {
                self.screens_off.push(o.clone());
                self.backend_switch_off(&o.name());
                left.push(o.name());
            }
        }
        (joined, left)
    }

    /// Puts every screen in its place with its size and direction.
    pub fn apply_screens(&mut self) {
        let (joined, left) = self.switch_screens();
        self.place_screens();
        for name in joined {
            self.bring_home(&name);
        }
        for name in left {
            self.send_away(&name);
        }
    }

    fn place_screens(&mut self) {
        let mut next_x = 0;
        let mut placed: Vec<(String, Rect)> = Vec::new();
        let names: Vec<String> = self.screens.iter().map(|s| s.name.clone()).collect();
        for name in names {
            let Some(s) = self.screen(&name) else { continue };
            let set = self.screen_settings(s);
            let output = s.output.clone();
            let modes = output.modes();
            let mode = pick_mode(&set.mode, &modes, output.preferred_mode());
            if let Some(m) = mode
                && output.current_mode() != Some(m)
            {
                self.backend_set_mode(&name, m);
            }
            let turn = transform(set.rotation);
            let Some(mode) = output.current_mode() else { continue };
            let physical = turn.transform_size(mode.size);
            let mm = output.physical_properties().size.w;
            let scale = if set.scale > 0.0 { set.scale.max(0.5) } else { usual_scale(mode.size.w, mm) };
            output.change_current_state(Some(mode), Some(turn), Some(Scale::Fractional(scale)), None);
            let size = physical.to_f64().to_logical(scale).to_i32_round::<i32>();
            let at = set.position.split_once([',', 'x']).and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)));
            let mirrored = placed.iter().find(|(n, _)| *n == set.mirror).map(|(_, r)| (r.loc.x, r.loc.y));
            let loc: (i32, i32) = mirrored.or(at).unwrap_or((next_x, 0));
            let r = rect(loc.0, loc.1, size.w.max(1), size.h.max(1));
            next_x = next_x.max(r.loc.x + r.size.w);
            placed.push((name.clone(), r));
        }
        // X11 programs can't be at places below zero, and a screen left alone doesn't keep its distance.
        let corner = (placed.iter().map(|p| p.1.loc.x).min().unwrap_or(0), placed.iter().map(|p| p.1.loc.y).min().unwrap_or(0));
        for (name, mut r) in placed {
            r.loc -= corner.into();
            let Some(s) = self.screen_mut(&name) else { continue };
            s.rect = r;
            let output = s.output.clone();
            output.change_current_state(None, None, None, Some(r.loc));
            layer_map_for_output(&output).arrange();
        }
        self.drawing.forget_sizes();
        self.resize_lock_surfaces();
        self.arrange_all();
        self.keep_windows_on_screens();
        self.pull_pointer_in();
        self.redraw_all();
        self.dirty = true;
    }

    /// A screen beside another one, or by name.
    pub fn find_screen(&self, to: &str, from: &str) -> Option<String> {
        if let Some(s) = self.screens.iter().find(|s| s.name.eq_ignore_ascii_case(to) || crate::rules::matches(to, &s.description())) {
            return Some(s.name.clone());
        }
        let here = self.screens.iter().position(|s| s.name == from)?;
        if to == "next" {
            return Some(self.screens[(here + 1) % self.screens.len()].name.clone());
        }
        let others: Vec<&Screen> = self.screens.iter().filter(|s| s.name != from).collect();
        let rects: Vec<Rect> = others.iter().map(|s| s.rect).collect();
        nearest(self.screens[here].rect, Dir::parse(to)?, &rects).map(|i| others[i].name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(w: i32, h: i32, hz: i32) -> Mode {
        Mode { size: (w, h).into(), refresh: hz * 1000 }
    }

    #[test]
    fn modes() {
        let all = [mode(1920, 1080, 60), mode(1920, 1080, 144), mode(1280, 720, 240), mode(3840, 2160, 30)];
        let pick = |t: &str| pick_mode(t, &all, Some(all[0])).unwrap();
        assert_eq!(pick("best"), all[1], "its own size, at the highest speed");
        assert_eq!(pick("1920x1080"), all[1]);
        assert_eq!(pick("1920x1080@60"), all[0]);
        assert_eq!(pick("1920x1080@59.94"), all[0]);
        assert_eq!(pick("3840x2160@60"), all[3]);
        assert_eq!(pick("640x480"), all[1], "a mode the screen doesn't have falls back to the best");
        assert_eq!(pick("nonsense"), all[1]);
        assert_eq!(pick_mode("best", &[], None), None);
    }

    #[test]
    fn one_screen_always_stays_on() {
        assert_eq!(in_use(&[true, true]), [true, true]);
        assert_eq!(in_use(&[false, true]), [false, true], "also the first one can be off");
        assert_eq!(in_use(&[false, false]), [true, false]);
        assert_eq!(in_use(&[false]), [true]);
        assert!(in_use(&[]).is_empty());
    }

    #[test]
    fn sizes() {
        for (px, mm, want) in [(1920, 527, 1.0), (3840, 597, 1.5), (3840, 344, 2.25), (1920, 344, 1.0), (2560, 597, 1.0), (1280, 0, 1.0)] {
            assert_eq!(usual_scale(px, mm), want, "{px} pixels on {mm} mm");
        }
    }
}
