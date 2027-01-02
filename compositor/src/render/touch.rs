// SPDX-License-Identifier: GPL-3.0-or-later
//! What answers the pointer: light that follows it over glass, and a ring where it pressed.

use std::time::Duration;

use iterum_components::{Material, Moment};
use smithay::utils::{Logical, Point};

use super::elements::ShapeKind;
use super::{Elem, View, WinElem};
use crate::anim::{Tween, mix, play};
use crate::geometry::{Rect, rect};
use crate::state::State;

/// How long the light takes to come and to go.
const FADE: Duration = Duration::from_millis(350);
/// How far the light reaches from the pointer.
const REACH: i32 = 220;

#[derive(Default)]
pub struct Touch {
    rings: Vec<(Point<f64, Logical>, Tween)>,
    /// The pane with the light: its number, how bright it was when that changed, when, and whether it goes on.
    light: Option<(u64, f32, Duration, bool)>,
}

impl Touch {
    fn bright(&self, key: u64, now: Duration) -> f32 {
        let Some((_, from, since, on)) = self.light.filter(|(k, ..)| *k == key) else { return 0.0 };
        let share = (now.saturating_sub(since).as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        from + (if on { 1.0 } else { 0.0 } - from) * share
    }

    /// True while something still changes.
    pub fn step(&mut self, now: Duration) -> bool {
        self.rings.retain(|(_, t)| !t.done(now));
        let fades = self.light.is_some_and(|(_, _, since, _)| now.saturating_sub(since) < FADE);
        if !fades && self.light.is_some_and(|(.., on)| !on) {
            self.light = None;
        }
        fades || !self.rings.is_empty()
    }
}

impl State {
    /// The main button went down. Games and videos that fill the screen get no ring.
    pub fn pressed_at(&mut self, p: Point<f64, Logical>) {
        let screen = self.screens.iter().find(|s| s.rect.to_f64().contains(p)).map(|s| s.name.clone());
        if self.lock.active || screen.is_none_or(|s| self.fullscreen_on(&s).is_some()) {
            return;
        }
        let now = self.now();
        if let Some(play) = play(Moment::Press, &self.set.animations, self.no_movement()) {
            let rings = &mut self.drawing.touch.rings;
            // Someone who presses very fast sees the last few.
            if rings.len() > 4 {
                rings.remove(0);
            }
            rings.push((p, Tween::new(now, play)));
            self.redraw_all();
        }
    }

    pub(super) fn draw_rings(&mut self, view: View, area: Rect, now: Duration, out: &mut Vec<Elem>) {
        let flat = self.set.theme.material == Material::Flat;
        let color = if flat { [0.25; 4] } else { super::color(&self.set.theme.accent).map(|v| v * 0.5) };
        let Some(p) = self.drawing.programs.as_ref().map(|p| p.frame.clone()) else { return };
        for (n, (at, t)) in self.drawing.touch.rings.clone().into_iter().enumerate() {
            if !area.to_f64().contains(at) {
                continue;
            }
            let size = mix(10.0, 72.0, t.share(now)).round() as i32;
            let place = rect(at.x.round() as i32 - size / 2, at.y.round() as i32 - size / 2, size, size);
            let s = self.drawing.shapes.entry((u64::MAX, ShapeKind::Ring(n as u8))).or_default();
            s.used = self.drawing.frame;
            let fade = (1.0 - t.share(now)) as f32;
            let radius = view.length(if flat { size / 5 } else { size / 2 });
            let none = iterum_schema::Gradient::solid("#00000000");
            out.push(Elem::Plain(WinElem::Shape(s.frame(
                &p,
                view.px(place),
                super::elements::Corner { radius, power: 2.0 },
                0.0,
                view.length(size) + 1.0,
                color,
                &none,
                fade,
            ))));
        }
    }

    /// Light on a bar of glass while the pointer is over it.
    pub(super) fn draw_light(&mut self, key: u64, view: View, area: Rect, radius: i32, alpha: f32, out: &mut Vec<Elem>) {
        if !self.set.glass() || !self.live_glass() {
            return;
        }
        let (now, p) = (self.now(), self.pointer.current_location());
        let over = area.to_f64().contains(p) && !self.cursor_hidden;
        let bright = self.drawing.touch.bright(key, now);
        let touch = &mut self.drawing.touch;
        match touch.light {
            Some((k, _, _, on)) if k == key && on != over => touch.light = Some((key, bright, now, over)),
            Some((k, ..)) if k == key => {}
            _ if over => touch.light = Some((key, 0.0, now, true)),
            _ => return,
        }
        let Some(program) = self.drawing.programs.as_ref().map(|p| p.light.clone()) else { return };
        let s = self.drawing.shapes.entry((key, ShapeKind::Light)).or_default();
        s.used = self.drawing.frame;
        let place = view.px(area);
        let at = view.point(p.to_i32_round()) - place.loc;
        let e = s.light(&program, place, [at.x as f32, at.y as f32], view.length(REACH), view.length(radius), bright * alpha);
        out.push(Elem::Plain(WinElem::Shape(e)));
    }
}

pub fn is_bar(name: &str) -> bool {
    matches!(name, "iterum-taskbar" | "iterum-dock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_comes_and_goes_softly() {
        let ms = Duration::from_millis;
        let mut t = Touch { light: Some((7, 0.0, ms(1000), true)), ..Touch::default() };
        assert_eq!(t.bright(7, ms(1000)), 0.0);
        assert!((t.bright(7, ms(1175)) - 0.5).abs() < 0.01);
        assert_eq!(t.bright(7, ms(9000)), 1.0);
        assert_eq!(t.bright(8, ms(9000)), 0.0, "another pane stays dark");
        assert!(t.step(ms(1100)) && !t.step(ms(1400)), "a steady light needs no new frames");
        t.light = Some((7, 1.0, ms(2000), false));
        assert!(t.step(ms(2100)) && t.light.is_some());
        assert!(!t.step(ms(2400)) && t.light.is_none());
    }
}
