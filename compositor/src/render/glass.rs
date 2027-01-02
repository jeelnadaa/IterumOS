// SPDX-License-Identifier: GPL-3.0-or-later
//! Glass that shows what really lies behind it: windows, moving pictures and the wallpaper, blurred.
//!
//! For each piece of glass, everything below it is drawn once more at a quarter of the size, blurred,
//! and kept. It is only done again when something below changed. PCs that draw without a graphics
//! chip use the wallpaper alone, which costs nothing while things move.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::utils::{Relocate, RelocateRenderElement, RescaleRenderElement};
use smithay::backend::renderer::element::{Element, Id};
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexProgram, GlesTexture, Uniform};
use smithay::backend::renderer::{Bind, Color32F, Frame, Offscreen, Renderer};
use smithay::utils::{Buffer, Physical, Point, Rectangle, Scale, Size, Transform};
use tracing::warn;

use super::Elem;

/// How much smaller the picture behind glass is drawn, and then blurred.
const SMALL: i32 = 4;
/// Space around the glass that the blur reaches into.
const PAD: i32 = 64;

/// How it is blurred, as the settings of windows say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct How {
    pub size: f32,
    pub passes: u32,
    pub saturation: f32,
    pub dark: bool,
}

impl How {
    /// How often it goes over the picture, and how far each time. With the usual settings it is once, and 30 px on the
    /// screen: 7.5 here. The kernel has a width of 4 steps.
    fn rounds(self) -> (u32, f32) {
        let wide = 7.5 * (self.size / 4.0) * (self.passes as f32 / 3.0).sqrt();
        // One round with steps that are too far apart would show a pattern instead of a blur.
        let rounds = (wide / 9.0).powi(2).ceil().clamp(1.0, 6.0);
        (rounds as u32, wide / rounds.sqrt() / 4.0)
    }
}

/// The blurred picture for one piece of glass. Its element looks here when it is drawn.
#[derive(Debug, Default)]
pub struct Behind {
    pub texture: Option<GlesTexture>,
    /// Counts up with each new picture, so that it is drawn again.
    pub count: usize,
}

pub type Slot = Rc<RefCell<Behind>>;

struct Piece {
    id: Id,
    slot: Slot,
    size: Size<i32, Physical>,
    /// Where it was, because the same things below look different from another place.
    at: Point<i32, Physical>,
    tracker: OutputDamageTracker,
    below: GlesTexture,
    half: GlesTexture,
    done: GlesTexture,
    used: u64,
}

#[derive(Default)]
pub struct Glass {
    pieces: HashMap<u64, Piece>,
    slots: HashMap<u64, (Id, Slot)>,
    round: u64,
}

impl Glass {
    /// The place where the picture for this piece will be. `None` in it means: not made yet.
    pub fn slot(&mut self, key: u64, id: &Id) -> Slot {
        let (known, slot) = self.slots.entry(key).or_insert_with(|| (id.clone(), Slot::default()));
        known.clone_from(id);
        slot.clone()
    }

    pub fn clear(&mut self) {
        self.pieces.clear();
        self.slots.clear();
    }

    /// Makes the pictures for all glass in a scene, from the lowest to the one in front, because
    /// glass can lie behind glass.
    pub fn fill(&mut self, r: &mut GlesRenderer, program: &GlesTexProgram, scene: &[Elem], back: Color32F, how: How) {
        self.round += 1;
        for i in (0..scene.len()).rev() {
            let Some((key, slot)) = self.slots.iter().find(|(_, (id, _))| id == scene[i].id()).map(|(k, (_, s))| (*k, s.clone())) else {
                continue;
            };
            let area = scene[i].geometry(1.0.into());
            if area.size.w < 1 || area.size.h < 1 {
                continue;
            }
            if let Err(e) = self.fill_one(r, program, key, slot, area, &scene[i + 1..], back, how, scene[i].id()) {
                warn!("Glass can't be drawn: {e}");
            }
        }
        // Panels that are closed.
        let round = self.round;
        self.pieces.retain(|_, p| p.used + 240 > round);
        self.slots.retain(|k, (_, s)| self.pieces.contains_key(k) || Rc::strong_count(s) > 1);
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_one(
        &mut self,
        r: &mut GlesRenderer,
        program: &GlesTexProgram,
        key: u64,
        slot: Slot,
        area: Rectangle<i32, Physical>,
        below: &[Elem],
        back: Color32F,
        how: How,
        id: &Id,
    ) -> Result<(), super::RenderError> {
        let size: Size<i32, Physical> = ((area.size.w + 2 * PAD) / SMALL + 1, (area.size.h + 2 * PAD) / SMALL + 1).into();
        let new = self.pieces.get(&key).is_none_or(|p| p.size != size || p.id != *id);
        if new {
            let mut make = |w: i32, h: i32| -> Result<GlesTexture, super::RenderError> {
                let s: Size<i32, Buffer> = (w.max(1), h.max(1)).into();
                Ok(r.create_buffer(Fourcc::Abgr8888, s)?)
            };
            let piece = Piece {
                id: id.clone(),
                slot: slot.clone(),
                size,
                at: area.loc,
                tracker: OutputDamageTracker::new(size, 1.0, Transform::Normal),
                below: make(size.w, size.h)?,
                half: make(size.w, size.h)?,
                done: make(size.w, size.h)?,
                used: self.round,
            };
            self.pieces.insert(key, piece);
        }
        let p = self.pieces.get_mut(&key).expect("just made");
        p.used = self.round;
        let fresh = new || p.at != area.loc || p.slot.borrow().texture.is_none();
        p.at = area.loc;
        p.slot = slot;
        let k = Scale::from(1.0 / f64::from(SMALL));
        let by = Point::<i32, Physical>::from((-(area.loc.x - PAD) / SMALL, -(area.loc.y - PAD) / SMALL));
        let around = Rectangle::<i32, Physical>::new(
            (area.loc.x - PAD, area.loc.y - PAD).into(),
            (area.size.w + 2 * PAD, area.size.h + 2 * PAD).into(),
        );
        let parts: Vec<_> = below
            .iter()
            .filter(|e| e.geometry(1.0.into()).overlaps(around))
            .map(|e| {
                RelocateRenderElement::from_element(RescaleRenderElement::from_element(e, Point::from((0, 0)), k), by, Relocate::Relative)
            })
            .collect();
        let changed = {
            let mut target = r.bind(&mut p.below)?;
            let done = p.tracker.render_output(r, &mut target, usize::from(!fresh), &parts, back)?;
            done.damage.is_some()
        };
        if !changed && !fresh {
            return Ok(());
        }
        let whole = Rectangle::<i32, Physical>::from_size(size);
        let src = Rectangle::from_size((f64::from(size.w), f64::from(size.h)).into());
        let (rounds, reach) = how.rounds();
        for n in 0..rounds * 2 {
            let last = n + 1 == rounds * 2;
            let across = n % 2 == 0;
            let (from, to) = match (n, across) {
                (0, _) => (p.below.clone(), &mut p.half),
                (_, true) => (p.done.clone(), &mut p.half),
                (_, false) => (p.half.clone(), &mut p.done),
            };
            let by = if across { [reach / size.w as f32, 0.0] } else { [0.0, reach / size.h as f32] };
            let finish = match (last, how.dark) {
                (false, _) => 0.0,
                (true, true) => 1.0,
                (true, false) => 2.0,
            };
            let mut target = r.bind(to)?;
            let mut frame = r.render(&mut target, size, Transform::Normal)?;
            let uniforms = [Uniform::new("step_by", by), Uniform::new("finish", finish), Uniform::new("saturation", how.saturation)];
            frame.render_texture_from_to(&from, src, whole, &[whole], &[], Transform::Normal, 1.0, Some(program), &uniforms)?;
            let _ = frame.finish()?;
        }
        let mut s = p.slot.borrow_mut();
        s.texture = Some(p.done.clone());
        s.count += 1;
        Ok(())
    }

    /// The part of a blurred picture that lies exactly behind the glass.
    pub fn part(size: Size<i32, Physical>) -> Rectangle<f64, Buffer> {
        let k = f64::from(SMALL);
        Rectangle::new((f64::from(PAD) / k, f64::from(PAD) / k).into(), (f64::from(size.w) / k, f64::from(size.h) / k).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_blur_costs_one_round_and_more_goes_further() {
        let how = |size, passes| How { size, passes, saturation: 1.9, dark: true }.rounds();
        assert_eq!(how(4.0, 3), (1, 7.5 / 4.0));
        let wide = |(n, r): (u32, f32)| (n as f32).sqrt() * r;
        assert!(wide(how(8.0, 3)) > 1.9 * wide(how(4.0, 3)) && wide(how(4.0, 8)) > wide(how(4.0, 3)));
        assert_eq!(how(20.0, 8).0, 6, "never more than six");
        assert!(how(0.5, 1).1 > 0.0);
    }
}
