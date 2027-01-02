// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts together what each screen shows, from the front to the back.

mod cursor;
mod elements;
mod glass;
mod looks;
mod text;
mod tone;
mod touch;
mod wallpaper;
pub mod wobble;

use std::collections::HashMap;
use std::time::Duration;

use iterum_components::{AnimationStyle, Effects, Material, Moment};
use iterum_schema::parse_color;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::element::surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree};
use smithay::backend::renderer::element::{Id, Kind, RenderElementStates};
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::{Bind, Color32F, Offscreen};
use smithay::desktop::{LayerSurface, PopupManager, layer_map_for_output};
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform};
use smithay::wayland::shell::wlr_layer::Layer;
use tracing::warn;

use elements::{Clipped, Corner, Pane, Picture, Programs, Shape, ShapeKind, Turned};
pub use elements::{Elem, Part as WinElem};
pub use text::{local_hour, local_minute};

use crate::anim::{Slide, Tween, mix, play};
use crate::fit::Level;
use crate::geometry::{Rect, Snap, Zone, rect};
use crate::input::{Part, title_bar, title_buttons};
use crate::screens::Redraw;
use crate::state::{Settings, State};
use crate::windows::Win;

type Px = Rectangle<i32, Physical>;

/// A picture of a window that is gone, while it fades away.
struct Ghost {
    screen: String,
    desktop: u32,
    texture: GlesTexture,
    /// In desktop coordinates, with its shadow.
    area: Rect,
    tween: Tween,
    moment: Moment,
    id: Id,
    /// The button it goes into or comes out of.
    icon: Option<Rect>,
    back: bool,
    window: u64,
}

/// Things kept between frames, so they aren't made again each time.
#[derive(Default)]
pub struct Drawing {
    /// Until then everything is drawn anew each time, to measure what it costs.
    pub measure_until: Option<Duration>,
    programs: Option<Programs>,
    shapes: HashMap<(u64, ShapeKind), Shape>,
    texts: text::Texts,
    cursors: cursor::Cursors,
    wallpaper: wallpaper::Wallpapers,
    ghosts: Vec<Ghost>,
    pub looks: looks::Looks,
    glass: glass::Glass,
    touch: touch::Touch,
    /// Since when the first picture is waited for.
    waits_since: Option<std::time::Instant>,
    /// The screens in other colours than they were made in.
    tones: HashMap<String, tone::Pass>,
    frame: u64,
}

impl Drawing {
    pub fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.theme != new.theme || old.palette != new.palette || old.dark != new.dark || old.title != new.title || old.tabs != new.tabs {
            self.texts.clear();
            self.shapes.clear();
            self.looks.clear();
            self.glass.clear();
        }
        if old.windows != new.windows || old.glass_look != new.glass_look {
            self.glass.clear();
        }
        if old.pointer != new.pointer {
            self.cursors.clear();
        }
        if old.wallpaper != new.wallpaper
            || old.dark != new.dark
            || old.windows.blur != new.windows.blur
            || old.windows.blur_passes != new.windows.blur_passes
            || old.windows.blur_size != new.windows.blur_size
            || (old.windows.blur_noise, old.windows.blur_saturation) != (new.windows.blur_noise, new.windows.blur_saturation)
        {
            self.wallpaper.clear();
        }
    }

    pub fn forget_sizes(&mut self) {
        self.texts.clear();
    }
}

/// Turns desktop coordinates into pixels of one screen.
#[derive(Clone, Copy)]
struct View {
    origin: Point<i32, Logical>,
    scale: Scale<f64>,
}

impl View {
    fn px(&self, r: Rect) -> Px {
        Rectangle::new(r.loc - self.origin, r.size).to_physical_precise_round(self.scale)
    }
    fn length(&self, v: i32) -> f32 {
        (f64::from(v) * self.scale.x).round() as f32
    }
    /// Part of a distance, in pixels.
    fn length_of(&self, (x, y): (i32, i32), share: f64) -> Point<i32, Physical> {
        Point::from((f64::from(x) * share * self.scale.x, f64::from(y) * share * self.scale.y)).to_i32_round()
    }
    fn point(&self, p: Point<i32, Logical>) -> Point<i32, Physical> {
        (p - self.origin).to_physical_precise_round(self.scale)
    }
    fn shifted(&self, by: Point<i32, Logical>) -> Self {
        Self { origin: self.origin - by, scale: self.scale }
    }
}

fn premultiplied(c: [f32; 4]) -> [f32; 4] {
    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
}

pub fn color(text: &str) -> [f32; 4] {
    premultiplied(parse_color(text).unwrap_or([0.0, 0.0, 0.0, 1.0]))
}

/// Black or white, whichever can be read on a colour.
fn text_on(background: &str) -> &'static str {
    let c = parse_color(background).unwrap_or([1.0; 4]);
    let bright = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let l = 0.2126 * bright(c[0]) + 0.7152 * bright(c[1]) + 0.0722 * bright(c[2]);
    if l > 0.179 { "#000000" } else { "#FFFFFF" }
}

/// The overview: every window at a place of its own.
pub struct Spread {
    places: HashMap<u64, iterum_ipc::Place>,
    dim: f64,
    blur: bool,
    open: bool,
    /// How far it was when it last changed its mind.
    from: f64,
    tween: Option<Tween>,
}

impl Spread {
    /// 0 is the usual desktop, 1 the overview.
    fn share(&self, now: Duration) -> f64 {
        let to = if self.open { 1.0 } else { 0.0 };
        self.tween.as_ref().map_or(to, |t| mix(self.from, to, t.progress(now)))
    }
}

/// What the scene is made for.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    Screen,
    /// Someone looks from outside. Private windows are left out.
    Capture {
        pointer: bool,
    },
    /// Kept as the old look while a new one takes its place. Shown only on this PC's own screens.
    Turn,
}

impl State {
    /// Everything on a screen, front to back, and the colour behind it.
    pub fn scene(&mut self, renderer: &mut GlesRenderer, screen: &str, what: For) -> (Vec<Elem>, Color32F) {
        let Some(s) = self.screen(screen) else { return (vec![], Color32F::BLACK) };
        let (area, scale, output) = (s.rect, s.scale(), s.output.clone());
        let view = View { origin: area.loc, scale: scale.into() };
        if self.drawing.programs.is_none() {
            match Programs::compile(renderer) {
                Ok(p) => self.drawing.programs = Some(p),
                Err(e) => warn!("Round corners and shadows don't work on this graphics card: {e}"),
            }
        }
        let now = self.now();
        let mut out: Vec<Elem> = Vec::new();
        if !matches!(what, For::Capture { pointer: false } | For::Turn) {
            self.draw_pointer(renderer, view, area, &mut out);
            if self.is_measuring(now) {
                // Something over the whole screen that nobody can see, and that is different each time.
                let a = if self.drawing.frame.is_multiple_of(2) { 0.001 } else { 0.002 };
                self.solid(u64::MAX, ShapeKind::Ring(u8::MAX), view, area, [0.0, 0.0, 0.0, a], &mut out);
            }
            self.draw_rings(view, area, now, &mut out);
        }
        if self.lock.active && !(what == For::Screen && self.shows_last_picture(screen)) {
            if let Some(l) = self.lock.surfaces.get(screen) {
                self.draw_tree(renderer, l.wl_surface(), (0, 0).into(), view.scale, 1.0, &mut out);
            }
            // Never anything else, even when the lock program shows nothing.
            return (out, Color32F::from([0.02, 0.02, 0.03, 1.0]));
        }
        // Others who look from outside get the new look at once: the old picture may hold something private.
        if what == For::Screen {
            self.draw_turn(screen, area, view, now, &mut out);
        }
        let hide = matches!(what, For::Capture { .. });
        // The overview shows the other windows too, and the bar.
        let full = self.fullscreen_on(screen).map(|w| w.id).filter(|_| self.spread.is_none());
        self.draw_layer(renderer, &output, Layer::Overlay, view, hide, &mut out);
        if full.is_none() {
            self.draw_layer(renderer, &output, Layer::Top, view, hide, &mut out);
        }
        if full.is_none() {
            self.draw_leaving(view, screen, now, &mut out);
            self.draw_frame(renderer, view, screen, area, &mut out);
        }
        self.draw_ghosts(view, screen, now, &mut out);
        self.draw_snap_place(view, screen, &mut out);
        self.draw_windows(renderer, view, screen, now, hide, full, &mut out);
        if full.is_none_or(|id| self.win(id).is_some_and(|w| w.style.opacity < 1.0 || w.moving.is_some() || w.opening.is_some())) {
            self.draw_layer(renderer, &output, Layer::Bottom, view, hide, &mut out);
            self.draw_layer(renderer, &output, Layer::Background, view, hide, &mut out);
            let mode = output.current_transform().transform_size(output.current_mode().map_or((1, 1).into(), |m| m.size));
            let set = self.set.clone();
            if let Some(e) = self.drawing.wallpaper.element(renderer, &set, screen, (mode.w, mode.h), &self.handle) {
                out.push(Elem::Plain(e));
            }
        }
        if self.live_glass()
            && let Some(p) = self.drawing.programs.as_ref().map(|p| p.soft.clone())
        {
            let mut glass = std::mem::take(&mut self.drawing.glass);
            let w = &self.set.windows;
            let how =
                glass::How { size: w.blur_size as f32, passes: w.blur_passes, saturation: w.blur_saturation as f32, dark: self.set.dark };
            glass.fill(renderer, &p, &out, color(&self.set.wallpaper.color).into(), how);
            self.drawing.glass = glass;
        }
        if self.zoom > 1.0 {
            let p = self.pointer.current_location();
            if area.to_f64().contains(p) {
                // The point under the pointer stays where it is.
                let origin = (p - area.loc.to_f64()).to_physical(view.scale).to_i32_round();
                out = out.into_iter().map(|e| e.zoomed(origin, self.zoom)).collect();
            }
        }
        (out, self.background())
    }

    /// What is seen where there is nothing, and before the wallpaper is read.
    pub fn background(&self) -> Color32F {
        color(&self.set.wallpaper.color).into()
    }

    /// The finished picture of a screen in the colours the user wants. `None` when they stay as they are.
    pub fn toned(
        &mut self,
        renderer: &mut GlesRenderer,
        name: &str,
        elements: &[Elem],
        back: Color32F,
    ) -> Option<([tone::Toned; 1], RenderElementStates)> {
        let Some(tone) = self.set.tone else {
            self.drawing.tones.clear();
            return None;
        };
        let program = self.drawing.programs.as_ref()?.tone.clone();
        let output = self.screen(name)?.output.clone();
        let size = output.current_transform().transform_size(output.current_mode()?.size);
        let scale = output.current_scale().fractional_scale();
        let mut pass = match self.drawing.tones.remove(name).filter(|p| p.fits(size, scale)) {
            Some(p) => p,
            None => tone::Pass::new(renderer, size, scale, tone).inspect_err(|e| warn!("No memory for other colours: {e}")).ok()?,
        };
        let done = pass.draw(renderer, &program, tone, elements, back);
        self.drawing.tones.insert(name.into(), pass);
        match done {
            Ok((e, states)) => Some(([e], states)),
            Err(e) => {
                warn!("{name} in other colours: {e}");
                None
            }
        }
    }

    // -- parts

    fn draw_tree(
        &self,
        renderer: &mut GlesRenderer,
        surface: &WlSurface,
        at: Point<i32, Physical>,
        scale: Scale<f64>,
        alpha: f32,
        out: &mut Vec<Elem>,
    ) {
        let tree: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            render_elements_from_surface_tree(renderer, surface, at, scale, alpha, Kind::Unspecified);
        out.extend(tree.into_iter().map(|e| Elem::Plain(WinElem::Surface(e))));
    }

    fn draw_popups(&self, renderer: &mut GlesRenderer, parent: &WlSurface, origin: Point<i32, Logical>, view: View, out: &mut Vec<Elem>) {
        for (popup, at) in PopupManager::popups_for_surface(parent) {
            let place = origin + at - popup.geometry().loc;
            self.draw_tree(renderer, popup.wl_surface(), view.point(place), view.scale, 1.0, out);
        }
    }

    fn draw_layer(&mut self, renderer: &mut GlesRenderer, output: &Output, layer: Layer, view: View, hide: bool, out: &mut Vec<Elem>) {
        let list: Vec<_> = {
            let map = layer_map_for_output(output);
            let mut all: Vec<_> = map.layers_on(layer).rev().filter_map(|l| Some((l.clone(), map.layer_geometry(l)?))).collect();
            // Bars lie over the menus, which come out from behind them.
            all.sort_by_key(|(l, _)| l.namespace() != "iterum-taskbar");
            all
        };
        let now = self.now();
        for (l, g) in list {
            let rule = crate::rules::panel(&self.set.rules.panels, l.namespace());
            if hide && rule.hide_from_sharing == Some(true) {
                continue;
            }
            let origin = view.origin + g.loc;
            self.draw_popups(renderer, l.wl_surface(), origin, view, out);
            let area = rect(origin.x, origin.y, g.size.w, g.size.h);
            let whole = self.screens.iter().find(|s| s.output == *output).map_or(area, |s| s.rect);
            let entering = self.entering(l.wl_surface().id_number(), now);
            let mut parts = Vec::new();
            self.panel_parts(renderer, &l, area, whole, view, entering.map_or(1.0, |(_, a)| a), &mut parts);
            match entering {
                Some((t, _)) => self.move_panel(&l, area, whole, view, now, &t, parts, out),
                None => out.extend(parts),
            }
        }
    }

    /// A panel at its place: its picture, shadow and what shines through.
    #[allow(clippy::too_many_arguments)]
    fn panel_parts(
        &mut self,
        renderer: &mut GlesRenderer,
        l: &LayerSurface,
        area: Rect,
        whole: Rect,
        view: View,
        alpha: f32,
        out: &mut Vec<Elem>,
    ) {
        let rule = crate::rules::panel(&self.set.rules.panels, l.namespace());
        let g = area;
        self.draw_tree(renderer, l.wl_surface(), view.point(area.loc), view.scale, alpha, out);
        {
            // Our own panels say how round they are in the theme. Others can ask for blur with a rule.
            let ours = l.namespace().starts_with("iterum-");
            // The overview is only what can be pressed. The windows behind it are what it is about.
            // The same goes for the editor, where one clicks on what is behind it.
            // And for what the assistant draws on top of everything.
            if matches!(l.namespace(), "iterum-menu-overview" | "iterum-edit" | "iterum-drawing") {
                return;
            }
            if !crate::handlers::has_picture(l.wl_surface()) || g.size.w < 2 || g.size.h < 2 {
                return;
            }
            // The first start lies on the softened picture in every design, and hides the rest.
            if l.namespace() == "iterum-menu-welcome" {
                self.backdrop(renderer, l.wl_surface().id_number(), view, area, whole, [0; 4], alpha, out);
                return;
            }
            // A bar against the edge of the screen has square corners.
            let afloat = l.namespace() == "iterum-taskbar" && self.set.bar_margin > 0;
            let area = if afloat { afloat_in(area, self.set.bar, self.set.bar_margin) } else { area };
            let attached = !afloat && (g.size.w >= whole.size.w || g.size.h >= whole.size.h);
            // Parts of the frame lie flat, and draw their own corners.
            let flat = self.set.frame.enabled;
            let radius = if attached || flat { 0 } else { self.set.theme.corners as i32 };
            let key = l.wl_surface().id_number();
            if touch::is_bar(l.namespace()) {
                self.draw_light(key, view, area, radius, alpha, out);
            }
            if ours && !attached && !flat && self.shadows() {
                let corner = (radius, self.set.windows.corner_shape as f32);
                self.shadow(key, view, area, corner, color(&self.set.windows.shadow_color), alpha, None, out);
            }
            if rule.blur.unwrap_or(ours && self.set.windows.blur && self.set.theme.opacity < 1.0) {
                self.backdrop(renderer, key, view, area, whole, [radius; 4], alpha, out);
            }
            if let Some(d) = rule.dim_behind {
                self.solid(key, ShapeKind::Dim, view, whole, [0.0, 0.0, 0.0, d as f32], out);
            }
        }
    }

    /// How much decoration there is: what the user fixed, or what the PC can do.
    pub fn effects(&self) -> Level {
        match self.set.theme.effects {
            Effects::Full => Level::Everything,
            Effects::Auto => self.fit.level(),
            Effects::Light => self.fit.level().max(Level::NoLiveGlass),
        }
    }

    /// Whether glass shows what really lies behind it.
    fn live_glass(&self) -> bool {
        self.set.glass() && self.effects() < Level::NoLiveGlass
    }

    fn shadows(&self) -> bool {
        self.set.windows.shadow && self.effects() < Level::NoShadows
    }

    /// Whether things are where they belong at once.
    /// How windows sway, if they do.
    pub fn soft(&self) -> Option<wobble::Soft> {
        let a = &self.set.animations;
        (a.enabled && a.wobble && !self.no_movement()).then_some(wobble::Soft {
            strength: a.wobble_strength,
            stiffness: a.wobble_stiffness,
            damping: a.wobble_damping,
        })
    }

    pub fn no_movement(&self) -> bool {
        self.set.theme.reduce_motion || self.effects() == Level::NoMovement
    }

    /// Whether the screen still keeps what the start animation left there. Without this, everybody would see
    /// black first, until the wallpaper is read.
    pub fn waits_for_first_picture(&mut self) -> bool {
        const LONGEST: std::time::Duration = std::time::Duration::from_secs(3);
        let Some(began) = self.drawing.waits_since else { return false };
        if self.drawing.wallpaper.complete() || began.elapsed() > LONGEST {
            self.drawing.waits_since = None;
            return false;
        }
        true
    }

    /// On a real screen, from the beginning.
    pub fn wait_for_first_picture(&mut self) {
        self.drawing.waits_since = Some(std::time::Instant::now());
        self.after(std::time::Duration::from_millis(3100), Self::redraw_all);
    }

    pub fn fit_changed(&mut self) {
        tracing::info!("Decoration that fits this PC: {}", self.fit.level().as_str());
        self.drawing.glass.clear();
        self.redraw_all();
    }

    /// The blurred wallpaper behind something see-through.
    #[allow(clippy::too_many_arguments)]
    fn backdrop(
        &mut self,
        renderer: &mut GlesRenderer,
        key: u64,
        view: View,
        area: Rect,
        screen: Rect,
        radius: [i32; 4],
        alpha: f32,
        out: &mut Vec<Elem>,
    ) {
        let Some(p) = self.drawing.programs.as_ref().map(|p| p.pane.clone()) else { return };
        let app = self.win(key).map(|w| w.app.clone());
        let (g, w) = app.map_or((&self.set.glass_look, &self.set.windows), |a| (self.set.glass_of(&a), self.set.windows_of(&a)));
        let pane = Pane {
            glass: [g.refraction as f32, g.fringes as f32, g.edge_light as f32, w.blur_noise as f32],
            tint: parse_color(&g.tint).unwrap_or([0.0; 4]),
            tone: [g.brightness as f32, g.contrast as f32],
            power: self.win(key).map_or(w.corner_shape as f32, |w| w.style.shape),
        };
        let Some(texture) = self.drawing.wallpaper.blurred(renderer, &self.set.wallpaper) else { return };
        let r = radius.map(|r| view.length(r));
        let s = self.drawing.shapes.entry((key, ShapeKind::Backdrop)).or_default();
        s.used = self.drawing.frame;
        let id = s.id();
        let mut picture = Picture::backdrop(id.clone(), texture, p, view.px(area), view.px(screen), r, alpha).with_pane(pane);
        if self.live_glass() {
            picture = picture.with_live(self.drawing.glass.slot(key, &id));
        }
        out.push(Elem::Plain(WinElem::Picture(picture)));
    }

    #[allow(clippy::too_many_arguments)]
    fn shadow(
        &mut self,
        key: u64,
        view: View,
        window: Rect,
        (radius, power): (i32, f32),
        c: [f32; 4],
        alpha: f32,
        glow: Option<[f32; 4]>,
        out: &mut Vec<Elem>,
    ) {
        let Some(p) = &self.drawing.programs else { return };
        let set = &self.set.windows;
        let reach = set.shadow_size as i32;
        for (kind, c, (dx, dy)) in [(ShapeKind::Glow, glow, (0, 0)), (ShapeKind::Shadow, Some(c), (set.shadow_x, set.shadow_y))] {
            let Some(c) = c.filter(|c| c[3] > 0.0) else { continue };
            let wider = f64::from(window.size.w.max(window.size.h)) * (set.shadow_scale - 1.0).max(0.0) / 2.0;
            let pad = reach + dx.abs().max(dy.abs()) + wider.ceil() as i32;
            let full = rect(window.loc.x - pad, window.loc.y - pad, window.size.w + 2 * pad, window.size.h + 2 * pad);
            let (px, w) = (view.px(full), view.px(window));
            let hole = Rectangle::<i32, Physical>::new(w.loc - px.loc, w.size);
            let at = hole.loc + Point::from((view.length(dx) as i32, view.length(dy) as i32));
            // Larger or smaller around its own middle. The light around a window always goes all around.
            let k = if kind == ShapeKind::Shadow { set.shadow_scale } else { 1.0 };
            let size: Size<i32, Physical> = hole.size.to_f64().upscale(k).to_i32_round();
            let shape = Rectangle::<i32, Physical>::new(at + Point::from(((hole.size.w - size.w) / 2, (hole.size.h - size.h) / 2)), size);
            let s = self.drawing.shapes.entry((key, kind)).or_default();
            s.used = self.drawing.frame;
            out.push(Elem::Plain(WinElem::Shape(s.shadow(
                &p.shadow,
                px,
                c,
                (view.length(reach).max(1.0), set.shadow_falloff as f32, set.shadow_hard && kind == ShapeKind::Shadow),
                Corner { radius: view.length(radius), power },
                shape,
                hole,
                alpha,
            ))));
        }
    }

    fn solid(&mut self, key: u64, kind: ShapeKind, view: View, area: Rect, c: [f32; 4], out: &mut Vec<Elem>) {
        let Some(p) = &self.drawing.programs else { return };
        let s = self.drawing.shapes.entry((key, kind)).or_default();
        s.used = self.drawing.frame;
        out.push(Elem::Plain(WinElem::Shape(s.solid(&p.frame, view.px(area), c))));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_windows(
        &mut self,
        renderer: &mut GlesRenderer,
        view: View,
        screen: &str,
        now: Duration,
        hide: bool,
        full: Option<u64>,
        out: &mut Vec<Elem>,
    ) {
        let Some(s) = self.screen(screen) else { return };
        let (area, desktop, slide) = (s.rect, s.desktop, s.slide);
        let hidden = s.hidden.clone();
        let hidden_slide = s.hidden_slide.clone();
        let ids: Vec<u64> = self
            .windows
            .iter()
            .rev()
            .filter(|w| w.screen == screen && w.mapped && !w.minimized && self.is_current_tab(w))
            .map(|w| w.id)
            .collect();

        // A hidden desktop comes down from the top, over a darker desktop.
        let shown = hidden_slide.as_ref().map(|(n, ..)| n.clone()).or(hidden.clone());
        if let Some(name) = shown {
            let p = hidden_slide.as_ref().map_or(1.0, |(_, on, t)| if *on { t.progress(now) } else { 1.0 - t.progress(now) });
            let down = ((p - 1.0) * f64::from(area.size.h)).round() as i32;
            let over: Vec<u64> = ids.iter().copied().filter(|id| self.win(*id).is_some_and(|w| w.hidden.as_ref() == Some(&name))).collect();
            for id in over {
                self.draw_window(renderer, id, view.shifted((0, down).into()), area, now, hide, out);
            }
            let dim = self.set.tiling.hidden_desktop_dim * p.clamp(0.0, 1.0);
            self.solid(u64::MAX, ShapeKind::Dim, view, area, [0.0, 0.0, 0.0, dim as f32], out);
        }

        let normal: Vec<u64> = ids.into_iter().filter(|id| self.win(*id).is_some_and(|w| w.hidden.is_none())).collect();
        let fade = slide.is_some_and(|s| s.style == AnimationStyle::Fade);
        for id in normal {
            let Some(w) = self.win(id) else { continue };
            let on_new = w.everywhere || w.desktop == desktop;
            let on_old = slide.is_some_and(|s| w.desktop == s.other && !w.everywhere);
            if !on_new && !on_old {
                continue;
            }
            let mut shift = (0, 0);
            if let Some(Slide { way, style, .. }) = slide.filter(|_| !w.everywhere && !fade) {
                // The new desktop pushes the old one out.
                let upright = style == AnimationStyle::SlideVertical;
                let length = f64::from(if upright { area.size.h } else { area.size.w }) + f64::from(self.set.desktops.gap);
                let p = slide.map_or(1.0, |s| s.progress(now));
                let share = if on_new { f64::from(way) * (1.0 - p) } else { -f64::from(way) * p };
                let by = (share * length).round() as i32;
                shift = if upright { (0, by) } else { (by, 0) };
            } else if on_old && slide.is_some_and(|s| s.progress(now) > 0.5) {
                continue;
            }
            let view = view.shifted(shift.into());
            let place = self.spread.as_ref().and_then(|s| Some((*s.places.get(&id)?, s.share(now))));
            if let (Some((place, p)), Some(w)) = (place, self.win(id)) {
                let o = w.outer(self.tab_height());
                let middle = Point::from((o.loc.x + o.size.w / 2, o.loc.y + o.size.h / 2));
                let by = view.length_of(((place.x.round() as i32) - middle.x, (place.y.round() as i32) - middle.y), p);
                let mut parts = Vec::new();
                self.draw_window(renderer, id, view, area, now, hide, &mut parts);
                out.extend(parts.into_iter().map(|e| e.moved(view.point(middle), mix(1.0, place.scale, p).into(), by)));
                continue;
            }
            self.draw_window(renderer, id, view, area, now, hide, out);
            // Nothing below a window that covers everything can be seen.
            if full == Some(id)
                && slide.is_none()
                && self.win(id).is_some_and(|w| w.style.opacity >= 1.0 && w.moving.is_none() && w.opening.is_none())
            {
                break;
            }
        }
        self.draw_spread_ground(renderer, view, area, now, out);
    }

    /// What lies between the windows and the wallpaper while the overview is open.
    fn draw_spread_ground(&mut self, renderer: &mut GlesRenderer, view: View, area: Rect, now: Duration, out: &mut Vec<Elem>) {
        let Some((p, dim, blur)) = self.spread.as_ref().map(|s| (s.share(now).clamp(0.0, 1.0), s.dim, s.blur)) else { return };
        self.solid(u64::MAX - 1, ShapeKind::Dim, view, area, [0.0, 0.0, 0.0, (dim * p) as f32], out);
        if blur {
            self.backdrop(renderer, u64::MAX - 1, view, area, area, [0; 4], p as f32, out);
        }
    }

    /// Opens the overview, moves its windows, or closes it when there are none.
    pub fn spread_windows(&mut self, windows: Vec<iterum_ipc::Place>, dim: f64, blur: bool) {
        let now = self.now();
        let open = !windows.is_empty();
        if !open && self.spread.is_none() {
            return;
        }
        let tween = crate::anim::play(Moment::Overview, &self.set.animations, self.no_movement()).map(|p| Tween::new(now, p));
        let places = windows.into_iter().filter(|p| p.scale > 0.0 && p.scale.is_finite()).map(|p| (p.window, p)).collect();
        match &mut self.spread {
            Some(s) => {
                if s.open != open {
                    (s.from, s.tween) = (s.share(now), tween);
                    s.open = open;
                }
                if open {
                    (s.places, s.dim, s.blur) = (places, dim.clamp(0.0, 1.0), blur);
                }
            }
            None => self.spread = Some(Spread { places, dim: dim.clamp(0.0, 1.0), blur, open, from: 0.0, tween }),
        }
        if !open && self.spread.as_ref().is_some_and(|s| s.tween.is_none()) {
            self.spread = None;
        }
        self.redraw_all();
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_window(
        &mut self,
        renderer: &mut GlesRenderer,
        id: u64,
        view: View,
        screen: Rect,
        now: Duration,
        hide: bool,
        out: &mut Vec<Elem>,
    ) {
        let Some(w) = self.win(id).filter(|w| !w.emerging) else { return };
        if hide && w.rule.hide_from_sharing == Some(true) {
            return;
        }
        let mut parts = Vec::new();
        let tab = self.tab_height();
        let shown = w.shown(now);
        let (target, moving) = (w.rect, w.moving.is_some());
        let (mut alpha, mut size) = (1.0, 1.0);
        let mut slide = (0, 0);
        if let Some(t) = &w.opening {
            let p = t.play();
            alpha = t.share(now);
            match p.style {
                AnimationStyle::Default | AnimationStyle::Grow => size = mix(p.from, 1.0, t.progress(now)),
                AnimationStyle::Slide | AnimationStyle::SlideVertical => slide.1 = ((1.0 - t.progress(now)) * 60.0) as i32,
                AnimationStyle::SlideHorizontal => slide.0 = ((1.0 - t.progress(now)) * 60.0) as i32,
                _ => {}
            }
        }
        let popups_at = w.rect.loc - w.window.geometry().loc + Point::from(slide);
        let surface = w.surface().clone();
        self.draw_popups(renderer, &surface, popups_at, view, out);

        let view = view.shifted(slide.into());
        if !moving && self.draw_swaying(renderer, id, view, now, out) {
            return;
        }
        self.window_parts(renderer, id, view, screen, alpha, now, &mut parts);
        if moving && (shown.size != target.size || shown.loc != target.loc) {
            // Drawn at its new size, then stretched to where it is on the way there.
            let Some(w) = self.win(id) else { return };
            let (to, from) = (view.px(w.outer(tab)), view.px(w.outer_of(shown, tab)));
            let s =
                Scale { x: f64::from(from.size.w) / f64::from(to.size.w.max(1)), y: f64::from(from.size.h) / f64::from(to.size.h.max(1)) };
            let by = from.loc - to.loc;
            out.extend(parts.into_iter().map(|e| e.moved(to.loc, s, by)));
        } else if (size - 1.0).abs() > 0.001 {
            let Some(w) = self.win(id) else { return };
            let o = view.px(w.outer(tab));
            let middle = o.loc + o.size.downscale(2).to_point();
            out.extend(parts.into_iter().map(|e| e.moved(middle, size.into(), (0, 0).into())));
        } else {
            out.extend(parts);
        }
    }

    /// A window that is dragged and sways. False if it doesn't, and then it is drawn as always.
    fn draw_swaying(&mut self, renderer: &mut GlesRenderer, id: u64, view: View, now: Duration, out: &mut Vec<Elem>) -> bool {
        let Some(w) = self.win(id) else { return false };
        let (Some(wobble), Some(program)) = (w.wobble.as_deref(), self.drawing.programs.as_ref().map(|p| p.bend.clone())) else {
            return false;
        };
        let wobble = wobble.clone();
        let shadow = if w.style.shadow.is_some() {
            self.set.windows.shadow_size as i32 + self.set.windows.shadow_y.abs().max(self.set.windows.shadow_x.abs())
        } else {
            0
        };
        let (outer, gid) = (w.outer(self.tab_height()), Id::from_wayland_resource(w.surface()).namespaced(9));
        // In steps, so that not every picture has another size.
        let pad = ((shadow + wobble.most().ceil() as i32 + 2) / 32 + 1) * 32;
        let area = rect(outer.loc.x - pad, outer.loc.y - pad, outer.size.w + 2 * pad, outer.size.h + 2 * pad);
        let mut parts = Vec::new();
        self.window_parts(renderer, id, View { origin: area.loc, scale: view.scale }, area, 1.0, now, &mut parts);
        let px = view.px(area);
        let Ok(texture) = render_to_texture(renderer, &parts, px.size, view.scale.x) else { return false };
        let (w, h) = (f64::from(area.size.w), f64::from(area.size.h));
        let inner = [f64::from(pad) / w, f64::from(pad) / h, f64::from(outer.size.w) / w, f64::from(outer.size.h) / h];
        let bent = Turned::bent(gid, texture, program, px, inner.map(|v| v as f32), wobble.for_shader(w, h), now.as_millis() as usize);
        out.push(Elem::Plain(WinElem::Turned(bent)));
        true
    }

    /// The window at its place: picture, title, border, blur, shadow.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn window_parts(
        &mut self,
        renderer: &mut GlesRenderer,
        id: u64,
        view: View,
        screen: Rect,
        alpha: f64,
        now: Duration,
        out: &mut Vec<Elem>,
    ) {
        let Some(w) = self.win(id) else { return };
        let dark = self.dark_for(&w.app);
        let style = w.style.clone();
        let tab = self.tab_height();
        let (outer, content) = (w.outer(tab), w.rect);
        let head = w.head(tab);
        let opacity = w.fading.as_ref().map_or(style.opacity, |(from, t)| mix(*from, style.opacity, t.share(now)));
        let a = (alpha * opacity) as f32;
        let geometry = w.window.geometry();
        let surface = w.surface().clone();
        let (own_title, focused, rule_dim) = (w.own_title, self.active == Some(id), w.rule.dim_around);
        let has_frame = !own_title || style.border > 0;
        let (o, c) = (view.px(outer), view.px(content));

        let asks = self.windows.iter().any(|w| w.parent == Some(id) && w.mapped && !w.minimized);
        let dim = if asks { style.dim.max(self.set.windows.dim_behind_dialog) } else { style.dim };
        if dim > 0.0 {
            self.solid(id, ShapeKind::Dim, view, outer, [0.0, 0.0, 0.0, (dim * alpha) as f32], out);
        }
        self.draw_title(renderer, id, view, a, out);

        // The program's picture, cut to the inside of the frame.
        let at = view.point(content.loc - geometry.loc);
        let tree: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            render_elements_from_surface_tree(renderer, &surface, at, view.scale, a, Kind::ScanoutCandidate);
        let inner = (style.radius - style.border).max(0);
        let top = if head > 0 { 0 } else { inner };
        let clip = self.drawing.programs.as_ref().map(|p| p.clip.clone()).filter(|_| inner > 0 && has_frame);
        for e in tree {
            out.push(Elem::Plain(match &clip {
                Some(p) => {
                    let r = [top, top, inner, inner].map(|r| view.length(r));
                    WinElem::Clipped(Clipped::new(e, p.clone(), c, r, style.shape))
                }
                None => WinElem::Surface(e),
            }));
        }
        if has_frame {
            let title_color = self.title_color(id, focused, dark);
            if let Some(p) = &self.drawing.programs {
                let s = self.drawing.shapes.entry((id, ShapeKind::Frame)).or_default();
                s.used = self.drawing.frame;
                let e = s.frame(
                    &p.frame,
                    o,
                    Corner { radius: view.length(style.radius), power: style.shape },
                    view.length(style.border),
                    view.length(head),
                    title_color,
                    &style.border_color,
                    a,
                );
                out.push(Elem::Plain(WinElem::Shape(e)));
            }
        }
        // Glass: behind the title bar, and behind whatever a program leaves see-through.
        let clear = crate::handlers::see_through(&surface, geometry);
        let allowed = self.win(id).is_some_and(|w| w.rule.blur != Some(false));
        let glass = self.set.glass() && allowed && (head > 0 || clear);
        if self.set.glass() && !allowed && clear {
            // Glass isn't wanted for this one, so it gets a calm ground instead.
            let c = color(if dark { "#14181E" } else { "#F6F7F9" });
            if let Some(p) = &self.drawing.programs {
                let s = self.drawing.shapes.entry((id, ShapeKind::Ground)).or_default();
                s.used = self.drawing.frame;
                let none = iterum_schema::Gradient::solid("#00000000");
                let e = s.frame(
                    &p.frame,
                    o,
                    Corner { radius: view.length(style.radius), power: style.shape },
                    0.0,
                    o.size.h as f32,
                    c,
                    &none,
                    alpha as f32,
                );
                out.push(Elem::Plain(WinElem::Shape(e)));
            }
        }
        if style.blur && a < 1.0 || glass {
            self.backdrop(renderer, id, view, outer, screen, [style.radius; 4], alpha as f32, out);
        }
        if let Some(c) = style.shadow.map(premultiplied).filter(|_| has_frame && self.shadows()) {
            self.shadow(id, view, outer, (style.radius, style.shape), c, alpha as f32, style.glow.map(premultiplied), out);
        }
        if let Some(d) = rule_dim {
            self.solid(id, ShapeKind::Around, view, screen, [0.0, 0.0, 0.0, (d * alpha) as f32], out);
        }
    }

    fn title_color(&self, id: u64, focused: bool, dark: bool) -> [f32; 4] {
        let set = self.win(id).map_or(&self.set.title, |w| self.set.title_of(&w.app));
        let own =
            if focused { &set.background } else { set.background_inactive.as_ref().map_or(&set.background, |_| &set.background_inactive) };
        if let Some(c) = own.as_ref().filter(|_| !self.set.theme.high_contrast) {
            return color(c);
        }
        if self.set.theme.material == Material::Flat && !self.set.theme.high_contrast {
            return color(&self.set.palette.surface);
        }
        if self.set.glass() {
            return color(match (dark, focused) {
                (true, true) => "#12161CA6",
                (true, false) => "#12161CC4",
                (false, true) => "#FAFBFDA6",
                (false, false) => "#FAFBFDC4",
            });
        }
        color(match (dark, focused, self.set.theme.high_contrast) {
            (true, _, true) => "#000000",
            (false, _, true) => "#FFFFFF",
            (true, true, _) => "#1A1F23",
            (true, false, _) => "#161B1F",
            (false, true, _) => "#F6FAFC",
            (false, false, _) => "#EDF1F3",
        })
    }

    /// One program can be light while everything else is dark.
    fn dark_for(&self, app: &str) -> bool {
        self.set.frame_of(app).map_or(self.set.dark, |f| f.dark)
    }

    /// Title, buttons and tabs.
    fn draw_title(&mut self, renderer: &mut GlesRenderer, id: u64, view: View, alpha: f32, out: &mut Vec<Elem>) {
        let Some(w) = self.win(id) else { return };
        let (bar, focused, title, app, tabs) = (title_bar(w), self.active == Some(id), w.title.clone(), w.app.clone(), self.tab_places(w));
        let over = w.style.over > 0;
        let set = self.set.title_of(&w.app).clone();
        let dark = self.dark_for(&w.app);
        let ink = match (dark, focused) {
            (true, true) => "#F6FAFC",
            (true, false) => "#9EA6AB",
            (false, true) => "#111619",
            (false, false) => "#555C61",
        };
        let own = if focused { &set.text } else { set.text_inactive.as_ref().map_or(&set.text, |_| &set.text_inactive) };
        let ink = own.as_deref().filter(|_| !self.set.theme.high_contrast).unwrap_or(ink);
        let font = self.set.theme.font.clone();
        let size = self.set.theme.font_size;
        let mut texts = std::mem::take(&mut self.drawing.texts);
        let mut made: Vec<(MemoryRenderBuffer, Point<i32, Physical>)> = Vec::new();
        if bar.size.h > 0 {
            let hover = self.input.hover.filter(|(i, _)| *i == id).map(|(_, p)| p);
            let pressed = self.input.pressed.filter(|(i, _)| *i == id).map(|(_, b)| b);
            let over_any = matches!(hover, Some(Part::Button(_)));
            let maximized = w_maximized(self.win(id));
            let places = title_buttons(&set, bar);
            let inks = text::Inks { accent: self.set.theme.accent.clone(), back: self.set.palette.surface.clone() };
            for (b, r) in &places {
                let px = view.px(*r);
                let on = hover == Some(Part::Button(*b));
                let look = text::ButtonLook {
                    button: *b,
                    hover: on,
                    group_hover: over_any,
                    pressed: pressed == Some(*b),
                    focused,
                    dark,
                    maximized,
                    style: set.button_style,
                };
                made.push((texts.button(look, &inks, (px.size.w, px.size.h), view.scale.x), px.loc));
            }
            let used: i32 = places.iter().map(|(_, r)| r.size.w).sum();
            let name = if title.is_empty() { app } else { title };
            let pad = 12;
            let room = (bar.size.w - used - 2 * pad).max(0);
            if room > 24 && !over {
                let left = if set.buttons_side == iterum_components::Side::Left { bar.loc.x + used + pad } else { bar.loc.x + pad };
                if let Some((buffer, width)) =
                    texts.line(&name, &font, size, ink, (view.length(room) as i32, view.length(bar.size.h) as i32), view.scale.x)
                {
                    let width = (f64::from(width) / view.scale.x) as i32;
                    let x = if set.center_title {
                        // In the middle of the whole bar if it fits there, or else of the free part.
                        let middle = bar.loc.x + (bar.size.w - width) / 2;
                        if middle >= left && middle + width <= left + room { middle } else { left + (room - width) / 2 }
                    } else {
                        left
                    };
                    made.push((buffer, view.point((x, bar.loc.y).into())));
                }
            }
        }
        if !tabs.is_empty() {
            let colors = self.set.tabs.clone();
            for (i, r) in &tabs {
                let current = *i == id;
                // With a line below it, the current tab has the same colour as the others.
                let ink = if current && colors.line == 0 { &colors.text_active } else { &colors.text_inactive };
                if colors.titles
                    && let Some(t) = self.win(*i).map(|w| if w.title.is_empty() { w.app.clone() } else { w.title.clone() })
                    && let Some((b, _)) = texts.line(
                        &t,
                        &font,
                        size,
                        ink,
                        (view.length(r.size.w - 16).max(1.0) as i32, view.length(r.size.h) as i32),
                        view.scale.x,
                    )
                {
                    made.push((b, view.point((r.loc.x + 8, r.loc.y).into())));
                }
            }
        }
        for (b, at) in made {
            if let Some(e) = text::element(renderer, &b, at, alpha) {
                out.push(Elem::Plain(WinElem::Memory(e)));
            }
        }
        self.drawing.texts = texts;
        if !tabs.is_empty() {
            let set = self.set.tabs.clone();
            let locked = self.win(id).and_then(|w| w.tabs).and_then(|t| self.tab_sets.get(&t)).is_some_and(|t| t.locked);
            for (i, r) in tabs {
                let g = if i != id {
                    &set.inactive
                } else if locked {
                    &set.locked
                } else {
                    &set.active
                };
                let g = if set.line > 0 { &set.inactive } else { g };
                let c = color(g.colors.first().map_or("#30353A", String::as_str)).map(|v| v * alpha);
                if set.line > 0 && i == id {
                    // In front of the tab, so it comes first.
                    let line = (set.line as i32).min(r.size.h);
                    // Not out over the round corners.
                    let in_by = (set.radius as i32).min(r.size.w / 4);
                    let under = rect(r.loc.x + in_by, r.loc.y + r.size.h - line, r.size.w - 2 * in_by, line);
                    let g = if locked { &set.locked } else { &set.active };
                    let c = color(g.colors.first().map_or("#F2B01E", String::as_str)).map(|v| v * alpha);
                    self.solid(i, ShapeKind::TabLine, view, under, c, out);
                }
                if set.radius == 0 {
                    self.solid(i, ShapeKind::Tab, view, r, c, out);
                } else if let Some(p) = &self.drawing.programs {
                    let s = self.drawing.shapes.entry((i, ShapeKind::Tab)).or_default();
                    s.used = self.drawing.frame;
                    let corner = Corner { radius: view.length(set.radius as i32), power: self.set.windows.corner_shape as f32 };
                    let px = view.px(r);
                    let e = s.frame(&p.frame, px, corner, 0.0, px.size.h as f32, c, g, 1.0);
                    out.push(Elem::Plain(WinElem::Shape(e)));
                }
            }
        }
    }

    /// Shows where a dragged window would go.
    fn draw_snap_place(&mut self, view: View, screen: &str, out: &mut Vec<Elem>) {
        let zone = match self.input.snap_to {
            Some(Snap::To(z)) => z,
            Some(Snap::Maximize) => Zone { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            _ => return,
        };
        if self.screen_at(self.pointer.current_location()).is_none_or(|s| s.name != screen) {
            return;
        }
        let area = zone.place(self.usable(screen), 8);
        let accent = parse_color(&self.set.theme.accent).unwrap_or([1.0; 4]);
        let radius = self.set.windows.corner_radius as i32;
        let corner = Corner { radius: view.length(radius), power: self.set.windows.corner_shape as f32 };
        let Some(p) = &self.drawing.programs else { return };
        let s = self.drawing.shapes.entry((u64::MAX, ShapeKind::Frame)).or_default();
        s.used = self.drawing.frame;
        let fill = premultiplied([accent[0], accent[1], accent[2], 0.18]);
        let line = iterum_schema::Gradient::solid(&self.set.theme.accent);
        let px = view.px(area);
        let e = s.frame(&p.frame, px, corner, view.length(2), px.size.h as f32, fill, &line, 1.0);
        out.push(Elem::Plain(WinElem::Shape(e)));
    }

    fn draw_ghosts(&mut self, view: View, screen: &str, now: Duration, out: &mut Vec<Elem>) {
        let done: Vec<u64> = self.drawing.ghosts.iter().filter(|g| g.back && g.tween.done(now)).map(|g| g.window).collect();
        self.drawing.ghosts.retain(|g| !g.tween.done(now));
        for id in done {
            if let Some(w) = self.win_mut(id) {
                w.emerging = false;
            }
        }
        let desktop = self.screen(screen).map_or(0, |s| s.desktop);
        for g in self.drawing.ghosts.iter().rev().filter(|g| g.screen == screen && g.desktop == desktop) {
            let play = g.tween.play();
            let t = g.tween.share(now);
            let p = if g.back { 1.0 - t } else { t };
            if let Some(icon) = g.icon {
                g.draw_to_icon(view, icon, p, play.style == AnimationStyle::Genie, out);
                continue;
            }
            if play.style == AnimationStyle::Unfold {
                // Uncovered from the left while it slides into its place.
                let shown = 1.0 - p;
                let by = -(p * if g.back { 170.0 } else { 90.0 }) as i32;
                let width = (f64::from(g.area.size.w) * shown).round() as i32;
                if width > 0 {
                    let area = view.px(rect(g.area.loc.x + by, g.area.loc.y, width, g.area.size.h));
                    let share = f64::from(width) / f64::from(g.area.size.w);
                    out.push(Elem::Plain(WinElem::Picture(Picture::columns(g.id.clone(), g.texture.clone(), share, area))));
                }
                continue;
            }
            let shrink = match (g.moment, play.style) {
                (Moment::WindowMinimize, AnimationStyle::Default) => mix(1.0, 0.6, p),
                (_, AnimationStyle::Default | AnimationStyle::Grow) => mix(1.0, play.from, p),
                _ => 1.0,
            };
            // A minimized window also sinks towards the taskbar.
            let sink = if g.moment == Moment::WindowMinimize { (p * 160.0) as i32 } else { 0 };
            let area = rect(g.area.loc.x, g.area.loc.y + sink, g.area.size.w, g.area.size.h);
            let px = view.px(area);
            let e = WinElem::Picture(Picture::plain(g.id.clone(), g.texture.clone(), px, (1.0 - p) as f32));
            let middle = px.loc + px.size.downscale(2).to_point();
            out.push(Elem::Plain(e).moved(middle, shrink.into(), (0, 0).into()));
        }
    }

    fn draw_pointer(&mut self, renderer: &mut GlesRenderer, view: View, area: Rect, out: &mut Vec<Elem>) {
        use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData};
        use smithay::utils::IsAlive;
        use smithay::wayland::compositor::with_states;
        let p = self.pointer.current_location();
        if !area.to_f64().contains(p) {
            return;
        }
        if let CursorImageStatus::Surface(s) = &self.cursor
            && !s.alive()
        {
            self.cursor = CursorImageStatus::default_named();
        }
        if !self.cursor_hidden {
            let at = (p - area.loc.to_f64()).to_physical(view.scale);
            let now = self.now();
            match (&self.own_cursor, &self.cursor) {
                (None, CursorImageStatus::Hidden) => {}
                (None, CursorImageStatus::Surface(s)) => {
                    let s = s.clone();
                    let hot =
                        with_states(&s, |d| d.data_map.get::<CursorImageSurfaceData>().map(|c| c.lock().expect("not poisoned").hotspot))
                            .unwrap_or_default();
                    let place = (at - hot.to_f64().to_physical(view.scale)).to_i32_round();
                    let tree: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                        render_elements_from_surface_tree(renderer, &s, place, view.scale, 1.0, Kind::Cursor);
                    out.extend(tree.into_iter().map(|e| Elem::Plain(WinElem::Surface(e))));
                }
                (own, named) => {
                    let icon = own.unwrap_or(if let CursorImageStatus::Named(i) = named { *i } else { Default::default() });
                    let set = self.set.pointer.clone();
                    if let Some((e, moving)) =
                        self.drawing.cursors.element(renderer, icon, &set.theme, f64::from(set.size) * view.scale.x, at, now)
                    {
                        out.push(Elem::Plain(WinElem::Memory(e)));
                        if moving {
                            self.drawing.cursors.moving = true;
                        }
                    }
                }
            }
        }
        if let Some((s, offset)) = self.dnd_icon.clone().filter(|(s, _)| s.alive()) {
            let at = (p - area.loc.to_f64() + offset.to_f64()).to_physical(view.scale).to_i32_round();
            self.draw_tree(renderer, &s, at, view.scale, 0.85, out);
        }
    }

    // -- keeping time

    pub fn redraw(&mut self, screen: &str) {
        if let Some(s) = self.screen_mut(screen) {
            s.redraw = match std::mem::take(&mut s.redraw) {
                Redraw::Idle | Redraw::Queued => Redraw::Queued,
                Redraw::Waiting { .. } => Redraw::Waiting { again: true },
                Redraw::Timer { token, .. } => Redraw::Timer { token, again: true },
            };
        }
    }

    fn is_measuring(&self, now: Duration) -> bool {
        self.drawing.measure_until.is_some_and(|t| now < t)
    }

    pub fn redraw_all(&mut self) {
        let names: Vec<String> = self.screens.iter().map(|s| s.name.clone()).collect();
        for n in names {
            self.redraw(&n);
        }
    }

    pub fn redraw_window(&mut self, id: u64) {
        if let Some(name) = self.win(id).filter(|w| self.is_visible(w)).map(|w| w.screen.clone()) {
            self.redraw(&name);
        }
        // Other programs may be recording it even when it can't be seen.
        self.capture_changed(id);
    }

    pub fn redraw_pointer(&mut self) {
        self.redraw_all();
    }

    /// Ends movements that are done. True while something still moves on a screen.
    pub fn step_animations(&mut self, screen: &str) -> bool {
        let now = self.now();
        let mut moving = std::mem::take(&mut self.drawing.cursors.moving);
        moving |= self.is_measuring(now);
        let soft = self.soft();
        for w in self.windows.iter_mut().filter(|w| w.screen == screen) {
            if let Some(s) = &mut w.wobble {
                if soft.is_some_and(|soft| s.step(now, soft)) { moving = true } else { w.wobble = None }
            }
            if w.opening.is_some_and(|t| t.done(now)) {
                w.opening = None;
            }
            if w.moving.as_ref().is_some_and(|(_, t)| t.done(now)) {
                w.moving = None;
            }
            if w.fading.is_some_and(|(_, t)| t.done(now)) {
                w.fading = None;
            }
            moving |= w.opening.is_some() || w.moving.is_some() || w.fading.is_some();
        }
        if let Some(s) = self.screen_mut(screen) {
            if s.slide.is_some_and(|s| s.done(now)) {
                s.slide = None;
            }
            if s.hidden_slide.as_ref().is_some_and(|(_, _, t)| t.done(now)) {
                s.hidden_slide = None;
            }
            // Held by fingers it stands still, until they move.
            moving |= s.slide.is_some_and(|s| s.tween.is_some()) || s.hidden_slide.is_some();
        }
        moving |= self.drawing.ghosts.iter().any(|g| g.screen == screen);
        if let Some(s) = &mut self.spread {
            if s.tween.as_ref().is_some_and(|t| t.done(now)) {
                s.tween = None;
            }
            moving |= s.tween.is_some();
            if s.tween.is_none() && !s.open {
                self.spread = None;
                // One more picture without it.
                moving = true;
            }
        }
        moving |= self.drawing.touch.step(now);
        moving |= self.step_looks(screen);
        self.drawing.frame += 1;
        // Shapes of windows that are long gone.
        let oldest = self.drawing.frame.saturating_sub(600);
        self.drawing.shapes.retain(|_, s| s.used >= oldest);
        moving
    }

    /// Keeps a picture of a window for its closing animation.
    pub fn snapshot(&mut self, id: u64, moment: Moment) {
        let now = self.now();
        let Some(play) = play(moment, &self.set.animations, self.no_movement()) else { return };
        let Some(w) = self.win(id).filter(|w| self.is_visible(w) && w.rule.animate != Some(false) && !w.fullscreen) else { return };
        let gid = ghost_id(w);
        // Going away again while still arriving: start over from the window's place.
        let known = self.drawing.ghosts.iter().any(|g| g.id == gid && !g.back);
        if known {
            return;
        }
        let (screen, desktop, outer) = (w.screen.clone(), w.desktop, w.outer(self.tab_height()));
        let Some(scale) = self.screen(&screen).map(crate::screens::Screen::scale) else { return };
        let pad = if w.style.shadow.is_some() {
            self.set.windows.shadow_size as i32 + self.set.windows.shadow_y.abs().max(self.set.windows.shadow_x.abs())
        } else {
            0
        };
        let area = rect(outer.loc.x - pad, outer.loc.y - pad, outer.size.w + 2 * pad, outer.size.h + 2 * pad);
        self.drawing.ghosts.retain(|g| g.id != gid);
        let icon = self.icon_of(id, moment);
        let made = self.with_renderer(|state, renderer| {
            let view = View { origin: area.loc, scale: scale.into() };
            let mut parts = Vec::new();
            state.window_parts(renderer, id, view, area, 1.0, now, &mut parts);
            render_to_texture(renderer, &parts, view.px(area).size, scale).ok()
        });
        if let Some(Some(texture)) = made {
            self.drawing.ghosts.push(Ghost {
                screen: screen.clone(),
                desktop,
                texture,
                area,
                tween: Tween::new(now, play),
                moment,
                id: gid,
                icon,
                back: false,
                window: id,
            });
            self.redraw(&screen);
        }
    }

    /// The button a window goes into, if its movement needs one.
    fn icon_of(&self, id: u64, moment: Moment) -> Option<Rect> {
        let style = play(moment, &self.set.animations, false)?.style;
        if moment != Moment::WindowMinimize || !matches!(style, AnimationStyle::ToIcon | AnimationStyle::Genie) {
            return None;
        }
        let w = self.win(id)?;
        let known = self.icons.get(&(w.app.clone(), w.screen.clone()));
        // Without a taskbar: the middle of the lower edge.
        let s = self.screen(&w.screen)?.rect;
        Some(known.copied().unwrap_or_else(|| rect(s.loc.x + s.size.w / 2 - 24, s.loc.y + s.size.h - 48, 48, 48)))
    }

    /// Lets a minimized window come back out of its button. False when it has no such movement.
    pub fn emerge(&mut self, id: u64) -> bool {
        if self.icon_of(id, Moment::WindowMinimize).is_none() {
            return false;
        }
        self.snapshot(id, Moment::WindowMinimize);
        match self.drawing.ghosts.last_mut().filter(|g| g.window == id) {
            Some(g) => {
                g.back = true;
                true
            }
            None => false,
        }
    }

    /// Lets a new window be pulled open. False when the settings ask for another movement.
    pub fn unfold(&mut self, id: u64) -> bool {
        let style = play(Moment::WindowOpen, &self.set.animations, self.no_movement()).map(|p| p.style);
        if style != Some(AnimationStyle::Unfold) {
            return false;
        }
        self.snapshot(id, Moment::WindowOpen);
        match self.drawing.ghosts.last_mut().filter(|g| g.window == id) {
            Some(g) => {
                g.back = true;
                true
            }
            None => false,
        }
    }

    /// One window by itself, for previews and recording.
    pub fn window_picture(&mut self, renderer: &mut GlesRenderer, id: u64, scale: f64) -> Option<(Vec<Elem>, Size<i32, Physical>)> {
        let w = self.win(id).filter(|w| w.mapped)?;
        let g = w.window.geometry();
        let size = g.size.to_physical_precise_round(scale);
        let surface = w.surface().clone();
        let at = (Point::from((0, 0)) - g.loc).to_physical_precise_round(scale);
        let mut out = Vec::new();
        self.draw_popups(renderer, &surface, Point::from((0, 0)) - g.loc, View { origin: (0, 0).into(), scale: scale.into() }, &mut out);
        self.draw_tree(renderer, &surface, at, scale.into(), 1.0, &mut out);
        Some((out, size))
    }
}

impl Ghost {
    /// Part of the way into its button. `p` is 0 at the window's place and 1 inside the button.
    fn draw_to_icon(&self, view: View, icon: Rect, p: f64, genie: bool, out: &mut Vec<Elem>) {
        let (from, to) = (view.px(self.area).to_f64(), view.px(icon).to_f64());
        let alpha = (1.0 - ((p - 0.7) / 0.3).clamp(0.0, 1.0)) as f32;
        if !genie {
            let m = |a: f64, b: f64| mix(a, b, p);
            let area = Rectangle::<f64, Physical>::new(
                (m(from.loc.x, to.loc.x), m(from.loc.y, to.loc.y)).into(),
                (m(from.size.w, to.size.w).max(1.0), m(from.size.h, to.size.h).max(1.0)).into(),
            );
            out.push(Elem::Plain(WinElem::Picture(Picture::plain(
                self.id.clone(),
                self.texture.clone(),
                area.to_i32_round(),
                alpha * (1.0 - 0.4 * p as f32),
            ))));
            return;
        }
        // First the lower edge narrows towards the button, then everything slides down through the neck.
        let down = to.loc.y > from.loc.y;
        let narrow = (p * 2.0).min(1.0);
        let slide = ((p - 0.3) / 0.7).clamp(0.0, 1.0);
        let slide = slide * slide;
        let (start, end) = (from.loc.y, from.loc.y + from.size.h);
        let goal = if down { to.loc.y } else { to.loc.y + to.size.h };
        // Thin rows make a smooth outline.
        let rows = (from.size.h as i32 / 3).clamp(24, 300);
        for i in 0..rows {
            let share = |k: i32| f64::from(k) / f64::from(rows);
            let place = |k: i32| {
                let y = start + (end - start) * share(k);
                y + (goal - if down { start } else { end }) * slide
            };
            let (mut top, mut bottom) = (place(i), place(i + 1));
            if down {
                (top, bottom) = (top.min(goal), bottom.min(goal))
            } else {
                (top, bottom) = (top.max(goal), bottom.max(goal))
            }
            if bottom - top < 0.5 {
                continue;
            }
            // How far this row is on its way from the window's place to the button.
            let along = if down { (top - start) / (goal - start).max(1.0) } else { (end - bottom) / (end - goal).max(1.0) };
            let along = along.clamp(0.0, 1.0);
            let ease = along * along * (3.0 - 2.0 * along) * narrow;
            let (x, w) = (mix(from.loc.x, to.loc.x, ease), mix(from.size.w, to.size.w, ease));
            let area = Rectangle::<f64, Physical>::new((x, top).into(), (w.max(1.0), bottom - top).into());
            let id = self.id.namespaced(100 + i as usize);
            let part = (share(i), share(i + 1));
            out.push(Elem::Plain(WinElem::Picture(Picture::strip(id, self.texture.clone(), part, area.to_i32_up(), alpha))));
        }
    }
}

fn w_maximized(w: Option<&Win>) -> bool {
    w.is_some_and(|w| w.place == crate::windows::Place::Maximized)
}

/// The same for each picture of one window, so it is only taken once.
fn ghost_id(w: &Win) -> Id {
    Id::from_wayland_resource(w.surface()).namespaced(7)
}

/// Where a floating bar is seen inside of the space it takes at the edge of the screen.
fn afloat_in(r: Rect, side: Option<iterum_components::Edge>, m: i32) -> Rect {
    use iterum_components::Edge;
    let (top, bottom) = (if side == Some(Edge::Bottom) { 0 } else { m }, if side == Some(Edge::Top) { 0 } else { m });
    let (left, right) = (if side == Some(Edge::Right) { 0 } else { m }, if side == Some(Edge::Left) { 0 } else { m });
    rect(r.loc.x + left, r.loc.y + top, (r.size.w - left - right).max(1), (r.size.h - top - bottom).max(1))
}

fn number_of(name: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    h.finish() | (1 << 63)
}

trait SurfaceNumber {
    fn id_number(&self) -> u64;
}

impl SurfaceNumber for WlSurface {
    fn id_number(&self) -> u64 {
        use smithay::reexports::wayland_server::Resource;
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.id().hash(&mut h);
        h.finish() | (1 << 63)
    }
}

pub type RenderError = Box<dyn std::error::Error>;

pub fn render_to_texture(
    renderer: &mut GlesRenderer,
    elements: &[Elem],
    size: Size<i32, Physical>,
    scale: f64,
) -> Result<GlesTexture, RenderError> {
    let buffer: Size<i32, Buffer> = (size.w.max(1), size.h.max(1)).into();
    let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, buffer)?;
    render_into(renderer, &mut texture, elements, size, scale, Color32F::TRANSPARENT)?;
    Ok(texture)
}

/// A picture without holes, for one that covers the whole screen.
fn render_to_opaque(
    renderer: &mut GlesRenderer,
    elements: &[Elem],
    size: Size<i32, Physical>,
    scale: f64,
    back: Color32F,
) -> Result<GlesTexture, RenderError> {
    let buffer: Size<i32, Buffer> = (size.w.max(1), size.h.max(1)).into();
    let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, buffer)?;
    render_into(renderer, &mut texture, elements, size, scale, back)?;
    Ok(texture)
}

pub fn render_into<T>(
    renderer: &mut GlesRenderer,
    target: &mut T,
    elements: &[Elem],
    size: Size<i32, Physical>,
    scale: f64,
    back: Color32F,
) -> Result<(), RenderError>
where
    GlesRenderer: Bind<T>,
{
    use smithay::backend::renderer::damage::OutputDamageTracker;
    let mut frame = renderer.bind(target)?;
    let mut tracker = OutputDamageTracker::new(size, scale, Transform::Normal);
    tracker.render_output(renderer, &mut frame, 0, elements, back)?.sync.wait()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use iterum_components::Edge;

    use super::*;

    #[test]
    fn a_floating_bar_has_space_on_three_sides() {
        let r = rect(0, 734, 1280, 66);
        assert_eq!(afloat_in(r, Some(Edge::Bottom), 10), rect(10, 734, 1260, 56));
        assert_eq!(afloat_in(rect(0, 0, 66, 800), Some(Edge::Left), 10), rect(10, 10, 56, 780));
        assert_eq!(afloat_in(rect(1214, 0, 66, 800), Some(Edge::Right), 10), rect(1214, 10, 56, 780));
    }
}
