// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws a screen in other colours. The picture is made as always, but into memory of the graphics card, and
//! goes from there to the screen through one small program. Only what changed is drawn again, also in the second
//! step. When no colours change, none of this runs.
//!
//! Screenshots and recordings don't go through here, so they have the true colours.

use iterum_components::Tone;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::{Element, Id, RenderElement, RenderElementStates};
use smithay::backend::renderer::gles::{GlesError, GlesFrame, GlesRenderer, GlesTexProgram, GlesTexture, Uniform};
use smithay::backend::renderer::utils::{CommitCounter, DamageBag, DamageSet, DamageSnapshot, OpaqueRegions};
use smithay::backend::renderer::{Bind, Color32F, Offscreen, Texture};
use smithay::utils::user_data::UserDataMap;
use smithay::utils::{Buffer, Physical, Rectangle, Scale, Size, Transform};

type Px = Rectangle<i32, Physical>;

pub struct Pass {
    texture: GlesTexture,
    tracker: OutputDamageTracker,
    id: Id,
    damage: DamageBag<i32, Physical>,
    size: Size<i32, Physical>,
    scale: f64,
    tone: Tone,
    used: bool,
}

/// The whole screen, once more.
pub struct Toned {
    id: Id,
    damage: DamageSnapshot<i32, Physical>,
    texture: GlesTexture,
    program: GlesTexProgram,
    size: Size<i32, Physical>,
    uniforms: [Uniform<'static>; 4],
}

impl Pass {
    pub fn new(r: &mut GlesRenderer, size: Size<i32, Physical>, scale: f64, tone: Tone) -> Result<Self, GlesError> {
        Ok(Self {
            texture: r.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())?,
            tracker: OutputDamageTracker::new(size, scale, Transform::Normal),
            id: Id::new(),
            damage: DamageBag::default(),
            size,
            scale,
            tone,
            used: false,
        })
    }

    pub fn fits(&self, size: Size<i32, Physical>, scale: f64) -> bool {
        self.size == size && (self.scale - scale).abs() < 0.001
    }

    pub fn draw<E: RenderElement<GlesRenderer>>(
        &mut self,
        r: &mut GlesRenderer,
        program: &GlesTexProgram,
        tone: Tone,
        elements: &[E],
        back: Color32F,
    ) -> Result<(Toned, RenderElementStates), super::RenderError> {
        let states = {
            let mut target = r.bind(&mut self.texture)?;
            let done = self.tracker.render_output(r, &mut target, usize::from(self.used), elements, back)?;
            if let Some(d) = done.damage {
                self.damage.add(d.iter().copied());
            }
            done.states
        };
        self.used = true;
        if self.tone != tone {
            self.tone = tone;
            self.damage.add([Rectangle::from_size(self.size)]);
        }
        let [red, green, blue] = tone.rows;
        let uniforms = [Uniform::new("red", red), Uniform::new("green", green), Uniform::new("blue", blue), Uniform::new("add", tone.add)];
        let program = program.clone();
        Ok((
            Toned {
                id: self.id.clone(),
                damage: self.damage.snapshot(),
                texture: self.texture.clone(),
                program,
                size: self.size,
                uniforms,
            },
            states,
        ))
    }
}

impl Element for Toned {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.damage.current_commit()
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(self.texture.size().to_f64())
    }
    fn geometry(&self, _: Scale<f64>) -> Px {
        Rectangle::from_size(self.size)
    }
    fn damage_since(&self, _: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.damage.damage_since(commit).unwrap_or_else(|| DamageSet::from_slice(&[Rectangle::from_size(self.size)]))
    }
    fn opaque_regions(&self, _: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::from_slice(&[Rectangle::from_size(self.size)])
    }
}

impl RenderElement<GlesRenderer> for Toned {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Px,
        damage: &[Px],
        opaque: &[Px],
        _: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        frame.render_texture_from_to(&self.texture, src, dst, damage, opaque, Transform::Normal, 1.0, Some(&self.program), &self.uniforms)
    }
}
