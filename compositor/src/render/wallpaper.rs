// SPDX-License-Identifier: GPL-3.0-or-later
//! The picture behind the windows, and its blurred copy behind panels.
//!
//! Pictures are read and scaled in a thread, so a large photo never delays the
//! desktop. The blur is made once from the wallpaper instead of again for every
//! frame, which makes it free while windows move.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use image::RgbaImage;
use iterum_components::Wallpaper;
use iterum_pictures::{Ready, Wish};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::ImportMem;
use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::reexports::calloop::{LoopHandle, channel};
use tracing::warn;

use super::elements::{Part, Picture};
use crate::state::{Settings, State};

type Key = (i32, i32);

/// How long after a wallpaper its light or dark counterpart is made ready.
const LATER: Duration = Duration::from_secs(6);

#[derive(Default)]
pub struct Wallpapers {
    /// Ready to draw, for each screen size.
    pictures: HashMap<Key, (Id, GlesTexture)>,
    blurred: Option<GlesTexture>,
    /// Made by the thread, not yet on the graphics card.
    arrived: Vec<Made>,
    asked: Vec<Key>,
    /// How many are still being made.
    waiting: usize,
    round: u64,
    /// The same, for threads that ask later whether they are still wanted.
    latest: Arc<AtomicU64>,
}

pub struct Made {
    round: u64,
    size: Key,
    ready: Ready,
}

fn upload(renderer: &mut GlesRenderer, picture: &RgbaImage) -> Option<GlesTexture> {
    let size = (picture.width() as i32, picture.height() as i32).into();
    renderer.import_memory(picture.as_raw(), Fourcc::Abgr8888, size, false).inspect_err(|e| warn!("The wallpaper can't be shown: {e}")).ok()
}

impl Wallpapers {
    pub fn clear(&mut self) {
        // The old picture stays until the new one is ready, so the screen doesn't flash.
        self.asked.clear();
        // Counted when they are asked for. A size that no screen has any more is never asked for.
        self.waiting = 0;
        self.round += 1;
        self.latest.store(self.round, Ordering::Relaxed);
    }

    pub fn arrived(&mut self, made: Made) {
        if made.round == self.round {
            self.waiting = self.waiting.saturating_sub(1);
            self.arrived.push(made);
        }
    }

    /// The pictures for the look of now were asked for, and all have arrived. A slow PC may not have drawn
    /// anything yet since the look changed, and then nobody has asked: that isn't complete.
    pub fn complete(&self) -> bool {
        self.waiting == 0 && !self.asked.is_empty()
    }

    fn take_new(&mut self, renderer: &mut GlesRenderer) {
        for m in std::mem::take(&mut self.arrived) {
            if let Some(t) = upload(renderer, &m.ready.picture) {
                self.pictures.insert(m.size, (Id::new(), t));
            }
            if let Some(t) = upload(renderer, &m.ready.blurred) {
                self.blurred = Some(t);
            }
        }
        if self.waiting == 0 && !self.asked.is_empty() {
            // Pictures for screens that are gone would only fill the memory.
            self.pictures.retain(|size, _| self.asked.contains(size));
        }
    }

    pub fn element(
        &mut self,
        renderer: &mut GlesRenderer,
        set: &Settings,
        _screen: &str,
        size: Key,
        handle: &LoopHandle<'static, State>,
    ) -> Option<Part> {
        self.take_new(renderer);
        if !self.asked.contains(&size) {
            self.asked.push(size);
            self.waiting += 1;
            self.ask(set, size, handle);
        }
        let (id, texture) = self.pictures.get(&size)?;
        let area = smithay::utils::Rectangle::from_size(size.into());
        Some(Part::Picture(Picture::plain(id.clone(), texture.clone(), area, 1.0)))
    }

    pub fn blurred(&mut self, renderer: &mut GlesRenderer, _: &Wallpaper) -> Option<GlesTexture> {
        self.take_new(renderer);
        self.blurred.clone()
    }

    fn ask(&self, set: &Settings, size: Key, handle: &LoopHandle<'static, State>) {
        let (tell, told) = channel::channel();
        let added = handle.insert_source(told, |event: channel::Event<Made>, (), state: &mut State| {
            if let channel::Event::Msg(mut made) = event {
                if let Some((file, pixels)) = made.ready.colors.take() {
                    state.picture_read(file, pixels);
                }
                state.drawing.wallpaper.arrived(made);
                state.redraw_all();
            }
        });
        if added.is_err() {
            return;
        }
        let round = self.round;
        let size_of = (size.0.max(1) as u32, size.1.max(1) as u32);
        let wish = Wish { wallpaper: set.wallpaper.clone(), dark: set.dark, size: size_of, windows: set.windows.clone() };
        let latest = self.latest.clone();
        std::thread::spawn(move || {
            let _ = tell.send(Made { round, size, ready: iterum_pictures::make(&wish) });
            // Changing between light and dark is likely next. Not now, when a program may just be starting.
            std::thread::sleep(LATER);
            // Not for a size or picture that was only there for a moment.
            if latest.load(Ordering::Relaxed) == round {
                iterum_pictures::prepare(&Wish { dark: !wish.dark, ..wish });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_that_were_asked_for_are_waited_for() {
        let made =
            |round, size| Made { round, size, ready: Ready { picture: RgbaImage::new(1, 1), blurred: RgbaImage::new(1, 1), colors: None } };
        let mut w = Wallpapers::default();
        w.clear();
        assert!(!w.complete(), "nobody asked for one yet, so there is none");
        w.asked.extend([(10, 10), (20, 20)]);
        w.waiting = 2;
        w.arrived(made(w.round, (10, 10)));
        assert!(!w.complete());
        w.arrived(made(w.round - 1, (20, 20)));
        assert!(!w.complete(), "one of the look before doesn't count");
        w.arrived(made(w.round, (20, 20)));
        assert!(w.complete());
    }
}
