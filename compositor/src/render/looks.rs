// SPDX-License-Identifier: GPL-3.0-or-later
//! What the designs add around the windows: the frame of the desktop, panels that move when they
//! open and close, and one look turning into another (SPEC section 4, "Three designs").

use std::collections::HashMap;
use std::time::Duration;

use iterum_components::{AnimationStyle, Edge, Moment, palette};
use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Physical, Point, Scale};
use smithay::wayland::shell::wlr_layer::Anchor;

use super::elements::{Picture, ShapeKind, Turned};
use super::{Elem, For, SurfaceNumber, View, WinElem, render_to_texture, text};
use crate::anim::{Curve, Play, Tween, mix, play};
use crate::geometry::{Rect, rect};
use crate::state::{Settings, State};

/// A panel that is gone, while it moves out.
pub struct Leaving {
    screen: String,
    texture: GlesTexture,
    /// In desktop coordinates, with its shadow.
    area: Rect,
    way: Way,
    tween: Tween,
    id: Id,
    number: u64,
}

/// From where a panel comes, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// How far away it starts.
    off: (i32, i32),
    /// The point it grows from.
    origin: Point<i32, Logical>,
    from: f64,
    fades: bool,
}

#[derive(Default)]
pub struct Looks {
    corners: Option<((String, i32), [MemoryRenderBuffer; 4])>,
    entering: HashMap<u64, Tween>,
    leaving: Vec<Leaving>,
    turn: Option<Turn>,
}

/// One look turning into another.
struct Turn {
    /// What each screen showed before.
    old: HashMap<String, (Id, GlesTexture)>,
    asked: Duration,
    /// Not known until the new look is complete.
    tween: Option<Tween>,
    play: Play,
    at: Point<f64, Logical>,
}

/// Programs need a moment to dress in the new look before it is shown.
const DRESSING: Duration = Duration::from_millis(260);
/// The most to wait for a large picture. Then the old look goes, whatever is still missing.
const LONGEST: Duration = Duration::from_millis(1500);

impl Looks {
    pub fn clear(&mut self) {
        self.corners = None;
    }
}

/// Whether two settings look different enough to be worth a transition.
fn differs(old: &Settings, new: &Settings) -> bool {
    old.theme.base != new.theme.base
        || old.theme.material != new.theme.material
        || old.theme.accent != new.theme.accent
        || old.theme.high_contrast != new.theme.high_contrast
        || old.dark != new.dark
        || old.palette != new.palette
        || old.wallpaper != new.wallpaper
        || old.frame.enabled != new.frame.enabled
}

/// How a panel moves. `side` is the edge it belongs to, `None` for one in the middle.
fn way(style: AnimationStyle, from: f64, g: Rect, screen: Rect, side: Option<Edge>) -> Way {
    let (right, bottom) = (g.loc.x + g.size.w, g.loc.y + g.size.h);
    let middle = Point::from((g.loc.x + g.size.w / 2, g.loc.y + g.size.h / 2));
    let still = Way { off: (0, 0), origin: middle, from: 1.0, fades: true };
    match (style, side) {
        (AnimationStyle::Drawer, Some(side)) => {
            let off = match side {
                Edge::Left => (screen.loc.x - right, 0),
                Edge::Right => (screen.loc.x + screen.size.w - g.loc.x, 0),
                Edge::Top => (0, screen.loc.y - bottom),
                Edge::Bottom => (0, screen.loc.y + screen.size.h - g.loc.y),
            };
            Way { off, fades: false, ..still }
        }
        (AnimationStyle::Default | AnimationStyle::Slide | AnimationStyle::SlideVertical | AnimationStyle::SlideHorizontal, side) => {
            let off = match side {
                Some(Edge::Left) => (-60, 0),
                Some(Edge::Right) => (60, 0),
                Some(Edge::Top) => (0, -60),
                Some(Edge::Bottom) => (0, 60),
                None => (0, 20),
            };
            Way { off, ..still }
        }
        (AnimationStyle::Grow, side) => {
            // Out of the corner that is nearest to what opened it.
            let near = |start: i32, size: i32, all: i32, length: i32| {
                let (before, after) = (start - all, all + length - start - size);
                if (before - after).abs() < 40 {
                    start + size / 2
                } else if before < after {
                    start
                } else {
                    start + size
                }
            };
            let origin = match side {
                Some(_) => {
                    (near(g.loc.x, g.size.w, screen.loc.x, screen.size.w), near(g.loc.y, g.size.h, screen.loc.y, screen.size.h)).into()
                }
                None => middle,
            };
            Way { origin, from, ..still }
        }
        _ => still,
    }
}

impl State {
    // -- the frame

    /// What the frame leaves free on a screen. The bar is part of the frame.
    pub fn frame_inside(&self, name: &str) -> Option<Rect> {
        if !self.set.frame.enabled {
            return None;
        }
        let s = self.screen(name)?;
        let size = self.set.frame.size as i32;
        let (w, h) = (s.rect.size.w, s.rect.size.h);
        let (mut left, mut top, mut right, mut bottom) = (size, size, size, size);
        // The map is locked while it is held, so it is asked for once.
        let map = layer_map_for_output(&s.output);
        for g in map.layers().filter(|l| l.namespace() == "iterum-taskbar").filter_map(|l| map.layer_geometry(l)) {
            if g.size.h >= h && g.size.w < w {
                if g.loc.x <= 0 { left = left.max(g.loc.x + g.size.w) } else { right = right.max(w - g.loc.x) }
            } else if g.size.w >= w && g.size.h < h {
                if g.loc.y <= 0 { top = top.max(g.loc.y + g.size.h) } else { bottom = bottom.max(h - g.loc.y) }
            }
        }
        Some(rect(s.rect.loc.x + left, s.rect.loc.y + top, (w - left - right).max(1), (h - top - bottom).max(1)))
    }

    pub(super) fn draw_frame(&mut self, renderer: &mut GlesRenderer, view: View, screen: &str, area: Rect, out: &mut Vec<Elem>) {
        let Some(inside) = self.frame_inside(screen) else { return };
        let color = if self.set.theme.high_contrast {
            if self.set.dark { "#000000" } else { "#FFFFFF" }.to_string()
        } else if self.set.frame.color == palette::FROM_WALLPAPER {
            self.set.palette.frame.clone()
        } else {
            self.set.frame.color.clone()
        };
        let (i, a) = (view.px(inside), view.px(area));
        let radius = (view.length(self.set.frame.radius as i32) as i32).min(i.size.w / 2).min(i.size.h / 2);
        let key = (color.clone(), radius);
        if self.drawing.looks.corners.as_ref().is_none_or(|(k, _)| *k != key) {
            let made = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(right, below)| corner(&color, radius, right == 1, below == 1));
            self.drawing.looks.corners = Some((key, made));
        }
        if radius > 0
            && let Some((_, corners)) = &self.drawing.looks.corners
        {
            let (far_x, far_y) = (i.loc.x + i.size.w - radius, i.loc.y + i.size.h - radius);
            let places = [(i.loc.x, i.loc.y), (far_x, i.loc.y), (far_x, far_y), (i.loc.x, far_y)];
            for (b, at) in corners.iter().zip(places) {
                if let Some(e) = text::element(renderer, b, Point::<i32, Physical>::from(at), 1.0) {
                    out.push(Elem::Plain(WinElem::Memory(e)));
                }
            }
        }
        let c = super::color(&color);
        let sides = [
            rect(area.loc.x, area.loc.y, area.size.w, inside.loc.y - area.loc.y),
            rect(area.loc.x, inside.loc.y + inside.size.h, area.size.w, area.loc.y + area.size.h - inside.loc.y - inside.size.h),
            rect(area.loc.x, inside.loc.y, inside.loc.x - area.loc.x, inside.size.h),
            rect(inside.loc.x + inside.size.w, inside.loc.y, area.loc.x + area.size.w - inside.loc.x - inside.size.w, inside.size.h),
        ];
        debug_assert!(a.size.w > 0);
        for (n, r) in sides.into_iter().enumerate().filter(|(_, r)| r.size.w > 0 && r.size.h > 0) {
            self.solid(super::number_of(screen), ShapeKind::Edge(n as u8), view, r, c, out);
        }
    }

    // -- panels

    /// The edge a panel belongs to: the bar's if it touches it, or else the one it is fixed to.
    fn side_of(&self, l: &LayerSurface) -> Option<Edge> {
        let a = l.cached_state().anchor;
        let (left, right) = (a.contains(Anchor::LEFT), a.contains(Anchor::RIGHT));
        let (top, bottom) = (a.contains(Anchor::TOP), a.contains(Anchor::BOTTOM));
        let mut sides = Vec::new();
        for (on, other, edge) in
            [(bottom, top, Edge::Bottom), (top, bottom, Edge::Top), (left, right, Edge::Left), (right, left, Edge::Right)]
        {
            if on && !other {
                sides.push(edge);
            }
        }
        let bar = self.set.bar;
        sides.iter().copied().find(|s| Some(*s) == bar).or(sides.first().copied())
    }

    fn panel_play(&self) -> Option<Play> {
        play(Moment::Panel, &self.set.animations, self.no_movement())
    }

    fn moves(&self, l: &LayerSurface) -> bool {
        let ours = l.namespace().starts_with("iterum-menu-") || l.namespace().starts_with("iterum-note");
        crate::rules::panel(&self.set.rules.panels, l.namespace()).animate.unwrap_or(ours)
    }

    fn panel_of(&self, surface: &WlSurface) -> Option<(String, LayerSurface, Rect)> {
        self.screens.iter().find_map(|s| {
            let map = layer_map_for_output(&s.output);
            let l = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)?;
            let g = map.layer_geometry(l)?;
            Some((s.name.clone(), l.clone(), rect(g.loc.x + s.rect.loc.x, g.loc.y + s.rect.loc.y, g.size.w, g.size.h)))
        })
    }

    /// A panel shows its first picture.
    pub fn panel_opens(&mut self, surface: &WlSurface) {
        let Some((_, l, _)) = self.panel_of(surface) else { return };
        self.speeds.menu_arrived(l.namespace());
        let number = surface.id_number();
        self.drawing.looks.leaving.retain(|p| p.number != number);
        if let Some(p) = self.panel_play().filter(|_| self.moves(&l)) {
            let now = self.now();
            self.drawing.looks.entering.insert(number, Tween::new(now, p));
        }
    }

    /// A panel is about to lose its picture. One is kept until it is out of sight.
    pub fn panel_closes(&mut self, surface: &WlSurface) {
        let number = surface.id_number();
        self.drawing.looks.entering.remove(&number);
        if !crate::handlers::has_picture(surface) || self.lock.active {
            return;
        }
        let Some((screen, l, g)) = self.panel_of(surface) else { return };
        let Some(p) = self.panel_play().filter(|_| self.moves(&l)) else { return };
        let Some((whole, scale)) = self.screen(&screen).map(|s| (s.rect, s.scale())) else { return };
        let way = way(p.style, p.from, g, whole, self.side_of(&l));
        let pad = if self.set.windows.shadow { self.set.windows.shadow_size as i32 + self.set.windows.shadow_y.abs() } else { 0 };
        let area = rect(g.loc.x - pad, g.loc.y - pad, g.size.w + 2 * pad, g.size.h + 2 * pad);
        let made = self.with_renderer(|state, renderer| {
            let view = View { origin: area.loc, scale: scale.into() };
            let mut parts = Vec::new();
            state.panel_parts(renderer, &l, g, whole, view, 1.0, &mut parts);
            render_to_texture(renderer, &parts, view.px(area).size, scale).ok()
        });
        if let Some(Some(texture)) = made {
            let now = self.now();
            // Leaving is quicker than arriving: nobody waits for it.
            let tween = Tween::new(now, Play { duration: p.duration.mul_f64(0.6), ..p });
            self.drawing.looks.leaving.push(Leaving { screen: screen.clone(), texture, area, way, tween, id: Id::new(), number });
            self.redraw(&screen);
        }
    }

    /// Moves the parts of a panel that is still on its way in.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn move_panel(
        &self,
        l: &LayerSurface,
        g: Rect,
        whole: Rect,
        view: View,
        now: Duration,
        t: &Tween,
        parts: Vec<Elem>,
        out: &mut Vec<Elem>,
    ) {
        let p = t.play();
        let way = way(p.style, p.from, g, whole, self.side_of(l));
        let left = 1.0 - t.progress(now);
        let by = view.length_of(way.off, left);
        let scale = mix(1.0, way.from, left);
        let origin = view.point(way.origin);
        out.extend(parts.into_iter().map(|e| e.moved(origin, Scale::from(scale), by)));
    }

    /// How solid a panel that is on its way in is, and how it moves.
    pub(super) fn entering(&self, number: u64, now: Duration) -> Option<(Tween, f32)> {
        let t = *self.drawing.looks.entering.get(&number)?;
        let fades = t.play().style != AnimationStyle::Drawer;
        Some((t, if fades { t.share(now) as f32 } else { 1.0 }))
    }

    pub(super) fn draw_leaving(&self, view: View, screen: &str, now: Duration, out: &mut Vec<Elem>) {
        for p in self.drawing.looks.leaving.iter().rev().filter(|p| p.screen == screen) {
            let gone = p.tween.share(now);
            let alpha = if p.way.fades { (1.0 - gone) as f32 } else { 1.0 };
            let e = Elem::Plain(WinElem::Picture(Picture::plain(p.id.clone(), p.texture.clone(), view.px(p.area), alpha)));
            let scale = mix(1.0, p.way.from, gone);
            out.push(e.moved(view.point(p.way.origin), Scale::from(scale), view.length_of(p.way.off, gone)));
        }
    }

    // -- a new look

    /// Keeps what is on the screens, because the settings are about to change how it looks.
    pub fn hold_look(&mut self, new: &Settings) {
        if self.lock.active || !differs(&self.set, new) || self.screens.is_empty() {
            return;
        }
        if self.drawing.looks.turn.is_some() {
            // Several changes at once, such as a colour that is being dragged: they join the first.
            return;
        }
        let quiet = new.theme.reduce_motion || self.effects() == crate::fit::Level::NoMovement;
        let Some(mut p) = play(Moment::Look, &new.animations, false) else { return };
        if quiet {
            p = Play { style: AnimationStyle::Fade, duration: Duration::from_millis(140), curve: Curve::Linear, from: 1.0 };
        }
        let now = self.now();
        let names: Vec<(String, Rect, f64)> = self.screens.iter().map(|s| (s.name.clone(), s.rect, s.scale())).collect();
        let old = self.with_renderer(|state, renderer| {
            let mut old = HashMap::new();
            for (name, area, scale) in names {
                let (parts, back) = state.scene(renderer, &name, For::Turn);
                let view = View { origin: area.loc, scale: scale.into() };
                let made = super::render_to_opaque(renderer, &parts, view.px(area).size, scale, back);
                if let Ok(t) = made {
                    old.insert(name, (Id::new(), t));
                }
            }
            old
        });
        let at = self.pointer.current_location();
        self.drawing.looks.turn = old.filter(|o| !o.is_empty()).map(|old| Turn { old, asked: now, tween: None, play: p, at });
    }

    pub(super) fn draw_turn(&mut self, screen: &str, area: Rect, view: View, now: Duration, out: &mut Vec<Elem>) {
        let Some(program) = self.drawing.programs.as_ref().map(|p| p.turn.clone()) else {
            self.drawing.looks.turn = None;
            return;
        };
        let Some(turn) = &self.drawing.looks.turn else { return };
        let Some((id, texture)) = turn.old.get(screen) else { return };
        let share = turn.tween.map_or(0.0, |t| t.share(now));
        let kind = match turn.play.style {
            AnimationStyle::Panes => 1.0,
            AnimationStyle::Drop => 2.0,
            AnimationStyle::Repeat => 3.0,
            _ => 0.0,
        };
        let at = (turn.at - area.loc.to_f64()).to_physical(view.scale);
        out.push(Elem::Plain(WinElem::Turned(Turned::new(
            id.clone(),
            texture.clone(),
            program,
            view.px(area),
            kind,
            share as f32,
            (at.x as f32, at.y as f32),
        ))));
    }

    /// Ends movements that are done. True while something still moves.
    pub(super) fn step_looks(&mut self, screen: &str) -> bool {
        let now = self.now();
        let looks = &mut self.drawing.looks;
        looks.entering.retain(|_, t| !t.done(now));
        looks.leaving.retain(|p| !p.tween.done(now));
        let ready = self.drawing.wallpaper.complete();
        if let Some(t) = &mut looks.turn {
            let waited = now.saturating_sub(t.asked);
            if t.tween.is_none() && (waited >= LONGEST || (waited >= DRESSING && ready)) {
                t.tween = Some(Tween::new(now, t.play));
            }
            if t.tween.is_some_and(|w| w.done(now)) {
                looks.turn = None;
            }
        }
        looks.turn.is_some() || !looks.entering.is_empty() || looks.leaving.iter().any(|p| p.screen == screen)
    }
}

/// A square in the colour of the frame with a round piece cut out of the inner side.
fn corner(color: &str, radius: i32, right: bool, below: bool) -> MemoryRenderBuffer {
    text::picture(radius, radius, |cx| {
        text::ink(cx, color, 1.0);
        let _ = cx.paint();
        cx.set_operator(cairo::Operator::DestOut);
        let r = f64::from(radius);
        cx.arc(if right { 0.0 } else { r }, if below { 0.0 } else { r }, r, 0.0, std::f64::consts::TAU);
        cx.set_source_rgba(0.0, 0.0, 0.0, 1.0);
        let _ = cx.fill();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        rect(0, 0, 1000, 600)
    }

    #[test]
    fn a_drawer_starts_just_out_of_sight() {
        let g = rect(64, 0, 640, 600);
        let w = way(AnimationStyle::Drawer, 0.9, g, screen(), Some(Edge::Left));
        assert_eq!((g.loc.x + g.size.w + w.off.0, w.off.1, w.fades), (0, 0, false));
        let g = rect(700, 0, 200, 90);
        assert_eq!(way(AnimationStyle::Drawer, 0.9, g, screen(), Some(Edge::Top)).off, (0, -90));
        assert_eq!(way(AnimationStyle::Drawer, 0.9, rect(300, 500, 90, 100), screen(), Some(Edge::Bottom)).off, (0, 100));
        assert_eq!(way(AnimationStyle::Drawer, 0.9, rect(900, 5, 90, 100), screen(), Some(Edge::Right)).off, (100, 0));
        assert!(way(AnimationStyle::Drawer, 0.9, g, screen(), None).fades, "in the middle there is nothing to come out of");
    }

    #[test]
    fn a_menu_grows_out_of_its_corner() {
        let top_right = way(AnimationStyle::Grow, 0.7, rect(690, 40, 300, 200), screen(), Some(Edge::Top));
        assert_eq!(top_right.origin, Point::from((990, 40)));
        let bottom_middle = way(AnimationStyle::Grow, 0.7, rect(350, 300, 300, 200), screen(), Some(Edge::Bottom));
        assert_eq!(bottom_middle.origin, Point::from((500, 500)));
        assert_eq!(way(AnimationStyle::Grow, 0.7, rect(350, 100, 300, 200), screen(), None).origin, Point::from((500, 200)));
    }

    #[test]
    fn only_a_new_look_is_worth_a_transition() {
        let old = Settings::default();
        assert!(!differs(&old, &old.clone()));
        let mut new = old.clone();
        new.theme.font_size += 1;
        new.windows.gap_inner += 3;
        assert!(!differs(&old, &new), "small changes show at once");
        new.wallpaper.picture = "horn".into();
        assert!(differs(&old, &new));
        let night = Settings { dark: !old.dark, ..old.clone() };
        assert!(differs(&old, &night));
    }
}
