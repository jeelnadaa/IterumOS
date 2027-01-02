// SPDX-License-Identifier: GPL-3.0-or-later
//! The kinds of things that can be drawn.

use iterum_schema::Gradient;
use smithay::backend::renderer::Texture;
use smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement;
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::utils::{Relocate, RelocateRenderElement, RescaleRenderElement};
use smithay::backend::renderer::element::{Element, Id, Kind, RenderElement, UnderlyingStorage};
use smithay::backend::renderer::gles::{
    GlesError, GlesFrame, GlesPixelProgram, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType, UniformValue,
};
use smithay::backend::renderer::utils::{CommitCounter, DamageSet, OpaqueRegions};
use smithay::utils::user_data::UserDataMap;
use smithay::utils::{Buffer, Physical, Point, Rectangle, Scale, Transform};

use super::color;

type Px = Rectangle<i32, Physical>;

smithay::backend::renderer::element::render_elements! {
    pub Part<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Clipped=Clipped,
    Shape=ShapeElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
    Picture=Picture,
    Turned=Turned,
}

pub type Scaled = RelocateRenderElement<RescaleRenderElement<Part>>;

smithay::backend::renderer::element::render_elements! {
    pub Elem<=GlesRenderer>;
    Plain=Part,
    Scaled=Scaled,
    Zoomed=RescaleRenderElement<Scaled>,
}

fn scaled(part: Part, origin: Point<i32, Physical>, scale: Scale<f64>, by: Point<i32, Physical>) -> Scaled {
    RelocateRenderElement::from_element(RescaleRenderElement::from_element(part, origin, scale), by, Relocate::Relative)
}

impl Elem {
    /// Stretched around a point, then moved.
    pub fn moved(self, origin: Point<i32, Physical>, scale: Scale<f64>, by: Point<i32, Physical>) -> Self {
        match self {
            Self::Plain(p) => Self::Scaled(scaled(p, origin, scale, by)),
            other => other,
        }
    }

    pub fn zoomed(self, origin: Point<i32, Physical>, zoom: f64) -> Self {
        let inner = match self {
            Self::Plain(p) => scaled(p, (0, 0).into(), 1.0.into(), (0, 0).into()),
            Self::Scaled(s) => s,
            other => return other,
        };
        Self::Zoomed(RescaleRenderElement::from_element(inner, origin, zoom))
    }
}

pub struct Programs {
    pub clip: GlesTexProgram,
    pub pane: GlesTexProgram,
    pub frame: GlesPixelProgram,
    pub shadow: GlesPixelProgram,
    pub turn: GlesTexProgram,
    pub soft: GlesTexProgram,
    pub light: GlesPixelProgram,
    pub tone: GlesTexProgram,
    pub bend: GlesTexProgram,
}

impl Programs {
    pub fn compile(r: &mut GlesRenderer) -> Result<Self, GlesError> {
        use UniformType::{_1f, _2f, _3f, _4f};
        let n = UniformName::new;
        Ok(Self {
            clip: r.compile_custom_texture_shader(
                include_str!("shaders/clip.frag"),
                &[n("part", _4f), n("shown", _2f), n("clip", _4f), n("radius", _4f), n("power", _1f)],
            )?,
            pane: r.compile_custom_texture_shader(
                include_str!("shaders/pane.frag"),
                &[
                    n("part", _4f),
                    n("shown", _2f),
                    n("clip", _4f),
                    n("radius", _4f),
                    n("glass", _4f),
                    n("tint", _4f),
                    n("tone", _2f),
                    n("power", _1f),
                ],
            )?,
            frame: r.compile_custom_pixel_shader(
                include_str!("shaders/frame.frag"),
                &[
                    n("radius", _1f),
                    n("power", _1f),
                    n("border", _1f),
                    n("head", _1f),
                    n("head_color", _4f),
                    n("color_a", _4f),
                    n("color_b", _4f),
                    n("color_c", _4f),
                    n("color_d", _4f),
                    n("colors", _1f),
                    n("angle", _1f),
                ],
            )?,
            light: r.compile_custom_pixel_shader(include_str!("shaders/light.frag"), &[n("at", _2f), n("reach", _1f), n("radius", _1f)])?,
            soft: r.compile_custom_texture_shader(
                include_str!("shaders/soft.frag"),
                &[n("step_by", _2f), n("finish", _1f), n("saturation", _1f)],
            )?,
            tone: r.compile_custom_texture_shader(
                include_str!("shaders/tone.frag"),
                &[n("red", _3f), n("green", _3f), n("blue", _3f), n("add", _1f)],
            )?,
            bend: r.compile_custom_texture_shader(
                include_str!("shaders/bend.frag"),
                &[n("inner", _4f), n("across", UniformType::Matrix4x4), n("down", UniformType::Matrix4x4)],
            )?,
            turn: r.compile_custom_texture_shader(
                include_str!("shaders/turn.frag"),
                &[n("kind", _1f), n("share", _1f), n("screen", _2f), n("at", _2f)],
            )?,
            shadow: r.compile_custom_pixel_shader(
                include_str!("shaders/shadow.frag"),
                &[
                    n("color", _4f),
                    n("blur", _1f),
                    n("fall", _1f),
                    n("hard", _1f),
                    n("radius", _1f),
                    n("power", _1f),
                    n("shape", _4f),
                    n("hole", _4f),
                ],
            )?,
        })
    }
}

/// A corner: how large it is in pixels, and its shape. 2 is a part of a circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub radius: f32,
    pub power: f32,
}

impl Corner {
    pub const SQUARE: Self = Self { radius: 0.0, power: 2.0 };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShapeKind {
    Frame,
    Shadow,
    Glow,
    Dim,
    Around,
    Tab,
    TabLine,
    Backdrop,
    /// A solid colour behind a window that would be see-through.
    Ground,
    /// Light under the pointer, on glass.
    Light,
    /// Where the pointer pressed. Several can still be fading.
    Ring(u8),
    /// One side of the frame around the desktop.
    Edge(u8),
}

/// Remembers a shape between frames, so it is only drawn again when it changes.
#[derive(Debug)]
pub struct Shape {
    id: Id,
    commit: CommitCounter,
    last: Vec<f32>,
    pub used: u64,
}

impl Shape {
    pub fn id(&self) -> Id {
        self.id.clone()
    }
}

impl Default for Shape {
    fn default() -> Self {
        Self { id: Id::new(), commit: CommitCounter::default(), last: vec![], used: 0 }
    }
}

fn list(r: Px) -> [f32; 4] {
    [r.loc.x as f32, r.loc.y as f32, r.size.w as f32, r.size.h as f32]
}

impl Shape {
    fn element(
        &mut self,
        program: &GlesPixelProgram,
        area: Px,
        alpha: f32,
        values: Vec<(&'static str, UniformValue)>,
        numbers: Vec<f32>,
    ) -> ShapeElement {
        let mut now = numbers;
        now.extend([area.size.w as f32, area.size.h as f32, alpha]);
        if self.last != now {
            self.last = now;
            self.commit.increment();
        }
        let uniforms = values.into_iter().map(|(n, v)| Uniform::new(n, v).into_owned()).collect();
        ShapeElement { id: self.id.clone(), commit: self.commit, program: program.clone(), area, alpha, uniforms }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        p: &GlesPixelProgram,
        area: Px,
        corner: Corner,
        border: f32,
        head: f32,
        head_color: [f32; 4],
        g: &Gradient,
        alpha: f32,
    ) -> ShapeElement {
        let c: Vec<[f32; 4]> = (0..4).map(|i| color(g.colors.get(i).or(g.colors.last()).map_or("#000000", String::as_str))).collect();
        let radius = corner.radius.min(area.size.w.min(area.size.h) as f32 / 2.0);
        let (count, angle) = (g.colors.len() as f32, (g.angle as f32).to_radians());
        let mut numbers = vec![radius, corner.power, border, head, count, angle];
        numbers.extend(head_color.iter().chain(c.iter().flatten()));
        let values = vec![
            ("radius", radius.into()),
            ("power", corner.power.into()),
            ("border", border.into()),
            ("head", head.into()),
            ("head_color", head_color.into()),
            ("color_a", c[0].into()),
            ("color_b", c[1].into()),
            ("color_c", c[2].into()),
            ("color_d", c[3].into()),
            ("colors", count.into()),
            ("angle", angle.into()),
        ];
        self.element(p, area, alpha, values, numbers)
    }

    pub fn light(&mut self, p: &GlesPixelProgram, area: Px, at: [f32; 2], reach: f32, radius: f32, alpha: f32) -> ShapeElement {
        let numbers = vec![at[0], at[1], reach, radius];
        let values = vec![("at", at.into()), ("reach", reach.into()), ("radius", radius.into())];
        self.element(p, area, alpha, values, numbers)
    }

    pub fn solid(&mut self, p: &GlesPixelProgram, area: Px, c: [f32; 4]) -> ShapeElement {
        // A frame that is all head.
        self.frame(p, area, Corner::SQUARE, 0.0, area.size.h as f32 + 1.0, c, &Gradient::solid("#00000000"), 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shadow(
        &mut self,
        p: &GlesPixelProgram,
        area: Px,
        c: [f32; 4],
        (blur, fall, hard): (f32, f32, bool),
        corner: Corner,
        shape: Px,
        hole: Px,
        alpha: f32,
    ) -> ShapeElement {
        let hard = if hard { 1.0f32 } else { 0.0 };
        let mut numbers = vec![blur, fall, hard, corner.radius, corner.power];
        numbers.extend(c.iter().chain(&list(shape)).chain(&list(hole)));
        let values = vec![
            ("color", c.into()),
            ("blur", blur.into()),
            ("fall", fall.into()),
            ("hard", hard.into()),
            ("radius", corner.radius.into()),
            ("power", corner.power.into()),
            ("shape", list(shape).into()),
            ("hole", list(hole).into()),
        ];
        self.element(p, area, alpha, values, numbers)
    }
}

/// Something drawn by a formula: borders, title bars, shadows.
#[derive(Debug)]
pub struct ShapeElement {
    id: Id,
    commit: CommitCounter,
    program: GlesPixelProgram,
    area: Px,
    alpha: f32,
    uniforms: Vec<Uniform<'static>>,
}

impl Element for ShapeElement {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((f64::from(self.area.size.w), f64::from(self.area.size.h)).into())
    }
    fn geometry(&self, _: Scale<f64>) -> Px {
        self.area
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
}

impl RenderElement<GlesRenderer> for ShapeElement {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Px,
        damage: &[Px],
        _: &[Px],
        _: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        let size = (self.area.size.w, self.area.size.h).into();
        frame.render_pixel_shader_to(&self.program, src, dst, size, Some(damage), self.alpha, &self.uniforms)
    }
}

fn clip_uniforms(part: Rectangle<f64, Buffer>, texture: (f64, f64), shown: Px, clip: Px, radius: [f32; 4]) -> Vec<Uniform<'static>> {
    let p = [
        (part.loc.x / texture.0) as f32,
        (part.loc.y / texture.1) as f32,
        (part.size.w / texture.0) as f32,
        (part.size.h / texture.1) as f32,
    ];
    let c = Rectangle::new(clip.loc - shown.loc, clip.size);
    vec![
        Uniform::new("part", p),
        Uniform::new("shown", [shown.size.w as f32, shown.size.h as f32]),
        Uniform::new("clip", list(c)),
        Uniform::new("radius", radius),
    ]
}

/// A program's picture with its corners cut round.
#[derive(Debug)]
pub struct Clipped {
    inner: WaylandSurfaceRenderElement<GlesRenderer>,
    program: GlesTexProgram,
    clip: Px,
    radius: [f32; 4],
    power: f32,
}

impl Clipped {
    pub fn new(inner: WaylandSurfaceRenderElement<GlesRenderer>, program: GlesTexProgram, clip: Px, radius: [f32; 4], power: f32) -> Self {
        Self { inner, program, clip, radius, power }
    }

    fn corners(&self, at: Point<i32, Physical>) -> Vec<Px> {
        let [tl, tr, br, bl] = self.radius.map(|r| r.ceil() as i32);
        let c = Rectangle::new(self.clip.loc - at, self.clip.size);
        let (right, bottom) = (c.loc.x + c.size.w, c.loc.y + c.size.h);
        [(c.loc.x, c.loc.y, tl), (right - tr, c.loc.y, tr), (right - br, bottom - br, br), (c.loc.x, bottom - bl, bl)]
            .into_iter()
            .filter(|(.., r)| *r > 0)
            .map(|(x, y, r)| Rectangle::new((x, y).into(), (r, r).into()))
            .collect()
    }
}

impl Element for Clipped {
    fn id(&self) -> &Id {
        self.inner.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }
    fn transform(&self) -> Transform {
        self.inner.transform()
    }
    fn geometry(&self, scale: Scale<f64>) -> Px {
        self.inner.geometry(scale)
    }
    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        let g = self.inner.geometry(scale);
        let inside = Rectangle::new(self.clip.loc - g.loc, self.clip.size);
        let regions: Vec<Px> = self.inner.opaque_regions(scale).iter().filter_map(|r| r.intersection(inside)).collect();
        Rectangle::subtract_rects_many(regions, self.corners(g.loc)).into_iter().collect()
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl RenderElement<GlesRenderer> for Clipped {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Px,
        damage: &[Px],
        opaque: &[Px],
        cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        // A picture that arrives turned would need its corners turned too. It's rare and fullscreen, so it stays square.
        let size = self.inner.buffer_size().to_f64();
        if self.transform() != Transform::Normal {
            return self.inner.draw(frame, src, dst, damage, opaque, cache);
        }
        let shown = self.inner.geometry(1.0.into());
        let mut uniforms = clip_uniforms(self.inner.src(), (size.w, size.h), shown, self.clip, self.radius);
        uniforms.push(Uniform::new("power", self.power));
        frame.override_default_tex_program(self.program.clone(), uniforms);
        let result = self.inner.draw(frame, src, dst, damage, opaque, cache);
        frame.clear_tex_program_override();
        result
    }

    fn underlying_storage(&self, renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        // The screen hardware can't cut corners.
        let _ = renderer;
        None
    }
}

/// How a pane of glass is drawn, in the numbers of `pane.frag`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub glass: [f32; 4],
    pub tint: [f32; 4],
    pub tone: [f32; 2],
    pub power: f32,
}

impl Pane {
    /// A number that changes when anything of it does, so that it is drawn again.
    fn mark(&self) -> usize {
        self.glass
            .iter()
            .chain(&self.tint)
            .chain(&self.tone)
            .chain([&self.power])
            .fold(7usize, |h, v| h.wrapping_mul(31).wrapping_add(v.to_bits() as usize))
    }
}

/// A picture of our own: blurred wallpaper or a window that is closing.
#[derive(Debug)]
pub struct Picture {
    id: Id,
    commit: CommitCounter,
    texture: GlesTexture,
    src: Rectangle<f64, Buffer>,
    area: Px,
    alpha: f32,
    clip: Option<(GlesTexProgram, [f32; 4])>,
    pane: Option<Pane>,
    /// What really lies behind, once it has been drawn. Until then the wallpaper is shown.
    live: Option<super::glass::Slot>,
}

impl Picture {
    pub fn plain(id: Id, texture: GlesTexture, area: Px, alpha: f32) -> Self {
        let s = texture.size().to_f64();
        // Its transparency changes each frame, so it's always drawn again.
        let commit = CommitCounter::from((alpha * 10000.0) as usize);
        Self { id, commit, texture, src: Rectangle::from_size(s), area, alpha, clip: None, pane: None, live: None }
    }

    /// Some rows of a picture, given as shares of its height.
    pub fn strip(id: Id, texture: GlesTexture, rows: (f64, f64), area: Px, alpha: f32) -> Self {
        let mut p = Self::plain(id, texture, area, alpha);
        let h = p.src.size.h;
        p.src.loc.y = h * rows.0;
        p.src.size.h = h * (rows.1 - rows.0);
        p
    }

    /// The left part of a picture, given as a share of its width.
    pub fn columns(id: Id, texture: GlesTexture, share: f64, area: Px) -> Self {
        let mut p = Self::plain(id, texture, area, 1.0);
        p.src.size.w *= share;
        p
    }

    /// The part of a picture as large as the screen that lies behind `area`.
    pub fn backdrop(id: Id, texture: GlesTexture, program: GlesTexProgram, area: Px, screen: Px, radius: [f32; 4], alpha: f32) -> Self {
        let s = texture.size().to_f64();
        let (kx, ky) = (s.w / f64::from(screen.size.w.max(1)), s.h / f64::from(screen.size.h.max(1)));
        let at = area.loc - screen.loc;
        let src = Rectangle::new(
            (f64::from(at.x) * kx, f64::from(at.y) * ky).into(),
            (f64::from(area.size.w) * kx, f64::from(area.size.h) * ky).into(),
        );
        let commit = CommitCounter::from((alpha * 10000.0) as usize + radius[0] as usize);
        Self { id, commit, texture, src, area, alpha, clip: Some((program, radius)), pane: None, live: None }
    }
}

impl Picture {
    pub fn with_pane(mut self, p: Pane) -> Self {
        self.commit = CommitCounter::from(p.mark() ^ (self.alpha * 10_000.0) as usize);
        self.pane = Some(p);
        self
    }

    pub fn with_live(mut self, slot: super::glass::Slot) -> Self {
        self.live = Some(slot);
        self
    }

    fn now(&self) -> (GlesTexture, Rectangle<f64, Buffer>) {
        let live = self.live.as_ref().and_then(|s| s.borrow().texture.clone());
        live.map_or_else(|| (self.texture.clone(), self.src), |t| (t, super::glass::Glass::part(self.area.size)))
    }
}

impl Element for Picture {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        match &self.live {
            Some(s) => {
                let pane = self.pane.as_ref().map_or(0, Pane::mark);
                CommitCounter::from((s.borrow().count * 20_011 + (self.alpha * 10_000.0) as usize + 1) ^ pane)
            }
            None => self.commit,
        }
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.now().1
    }
    fn geometry(&self, _: Scale<f64>) -> Px {
        self.area
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
}

impl RenderElement<GlesRenderer> for Picture {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Px,
        damage: &[Px],
        opaque: &[Px],
        _: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        let (texture, part) = self.now();
        if let Some((program, radius)) = &self.clip {
            let s = texture.size().to_f64();
            let mut all = clip_uniforms(part, (s.w, s.h), self.area, self.area, *radius);
            if let Some(p) = &self.pane {
                all.extend([
                    Uniform::new("glass", p.glass),
                    Uniform::new("tint", p.tint),
                    Uniform::new("tone", p.tone),
                    Uniform::new("power", p.power),
                ]);
            }
            frame.override_default_tex_program(program.clone(), all);
        }
        let result = frame.render_texture_from_to(&texture, src, dst, damage, opaque, Transform::Normal, self.alpha, None, &[]);
        if self.clip.is_some() {
            frame.clear_tex_program_override();
        }
        result
    }
}

/// A picture that one of our programs draws in its own way: the old look while a new one takes its place, or a window that
/// sways.
#[derive(Debug)]
pub struct Turned {
    id: Id,
    commit: CommitCounter,
    texture: GlesTexture,
    program: GlesTexProgram,
    area: Px,
    uniforms: Vec<Uniform<'static>>,
}

impl Turned {
    pub fn new(id: Id, texture: GlesTexture, program: GlesTexProgram, area: Px, kind: f32, share: f32, at: (f32, f32)) -> Self {
        let uniforms = vec![
            Uniform::new("kind", kind),
            Uniform::new("share", share),
            Uniform::new("screen", [area.size.w as f32, area.size.h as f32]),
            Uniform::new("at", [at.0, at.1]),
        ];
        Self { id, commit: CommitCounter::from((share * 1e6) as usize), texture, program, area, uniforms }
    }

    /// A window that sways. `inner` is where it is in the picture, as shares of it. Each picture is another one.
    pub fn bent(
        id: Id,
        texture: GlesTexture,
        program: GlesTexProgram,
        area: Px,
        inner: [f32; 4],
        (across, down): ([f32; 16], [f32; 16]),
        count: usize,
    ) -> Self {
        let matrix = |m: [f32; 16]| UniformValue::Matrix4x4 { matrices: vec![m], transpose: false };
        let uniforms = vec![Uniform::new("inner", inner), Uniform::new("across", matrix(across)), Uniform::new("down", matrix(down))];
        Self { id, commit: CommitCounter::from(count), texture, program, area, uniforms }
    }
}

impl Element for Turned {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(self.texture.size().to_f64())
    }
    fn geometry(&self, _: Scale<f64>) -> Px {
        self.area
    }
}

impl RenderElement<GlesRenderer> for Turned {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Px,
        damage: &[Px],
        opaque: &[Px],
        _: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        let normal = Transform::Normal;
        frame.render_texture_from_to(&self.texture, src, dst, damage, opaque, normal, 1.0, Some(&self.program), &self.uniforms)
    }
}
