// SPDX-License-Identifier: GPL-3.0-or-later
//! Screens: where they are, how large, and what they show.

use std::time::Duration;

use iterum_components::{Rotation, Screen as ScreenSettings};
use smithay::desktop::layer_map_for_output;
use smithay::output::{Mode, Output, Scale};
use smithay::reexports::calloop::RegistrationToken;
use smithay::utils::{Logical, Point, Transform};
use tracing::info;

use crate::anim::Tween;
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
    /// The desktop that is sliding away, and which way it goes.
    pub slide: Option<(u32, i32, Tween)>,
    /// The hidden desktop sliding in, or out when false.
    pub hidden_slide: Option<(String, bool, Tween)>,
    pub off: bool,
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
        let p = self.output.physical_properties();
        format!("{} {}", p.make, p.model).trim().to_string()
    }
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

    pub fn add_screen(&mut self, output: Output) {
        let name = output.name();
        let main = self.screens.first().map_or(1, |s| s.desktop);
        // A desktop rule can tie a desktop to this screen.
        let own = self.set.rules.desktops.iter().find(|r| r.screen.as_deref() == Some(&name)).and_then(|r| self.find_desktop(&r.desktop));
        let screen = Screen {
            output,
            name: name.clone(),
            rect: rect(0, 0, 1, 1),
            desktop: own.unwrap_or(main),
            hidden: None,
            redraw: Redraw::Idle,
            slide: None,
            hidden_slide: None,
            off: false,
        };
        info!("Screen {name} ({})", screen.description());
        self.screens.push(screen);
        self.apply_screens();
        // Windows that were on this screen before it was unplugged go back.
        let back: Vec<u64> = self.windows.iter().filter(|w| w.home_screen.as_deref() == Some(&name)).map(|w| w.id).collect();
        for id in back {
            self.put_on_screen(id, &name);
            if let Some(w) = self.win_mut(id) {
                w.home_screen = None;
            }
        }
        self.happened(iterum_components::Event::ScreenConnect, None);
    }

    pub fn remove_screen(&mut self, output: &Output) {
        let Some(i) = self.screens.iter().position(|s| s.output == *output) else { return };
        let gone = self.screens.remove(i);
        for l in layer_map_for_output(&gone.output).layers() {
            l.layer_surface().send_close();
        }
        info!("Screen {} is gone", gone.name);
        self.arrangements.retain(|(_, s), _| *s != gone.name);
        self.apply_screens();
        let target = self.main_screen_name();
        let lost: Vec<u64> = self.windows.iter().filter(|w| w.screen == gone.name).map(|w| w.id).collect();
        for id in lost {
            if let Some(w) = self.win_mut(id) {
                w.home_screen.get_or_insert_with(|| gone.name.clone());
            }
            if !target.is_empty() {
                self.put_on_screen(id, &target);
            }
        }
        self.happened(iterum_components::Event::ScreenDisconnect, None);
    }

    /// Puts every screen in its place with its size and direction.
    pub fn apply_screens(&mut self) {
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
            output.change_current_state(None, None, None, Some(r.loc));
            placed.push((name.clone(), r));
            let off = !set.enabled && placed.len() > 1;
            if let Some(s) = self.screen_mut(&name) {
                s.rect = r;
                s.off = off;
            }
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
    fn sizes() {
        for (px, mm, want) in [(1920, 527, 1.0), (3840, 597, 1.5), (3840, 344, 2.25), (1920, 344, 1.0), (2560, 597, 1.0), (1280, 0, 1.0)] {
            assert_eq!(usual_scale(px, mm), want, "{px} pixels on {mm} mm");
        }
    }
}
