// SPDX-License-Identifier: GPL-3.0-or-later
//! The picture behind the windows, and its blurred copy behind panels.
//!
//! Pictures are read and scaled in a thread, so a large photo never delays the
//! desktop. The blur is made once from the wallpaper instead of again for every
//! frame, which makes it free while windows move.

use std::collections::HashMap;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, Rgba, RgbaImage};
use iterum_components::{Fit, Wallpaper, palette};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::ImportMem;
use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::reexports::calloop::{LoopHandle, channel};
use tracing::warn;

use super::elements::{Part, Picture};
use crate::state::{Settings, State};

type Key = (i32, i32);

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
}

pub struct Made {
    round: u64,
    size: Key,
    picture: RgbaImage,
    blurred: RgbaImage,
    /// A small copy of a picture that isn't ours, to take colours from.
    colors: Option<(std::path::PathBuf, Vec<[u8; 3]>)>,
}

fn background(color: &str) -> Rgba<u8> {
    let c = iterum_schema::parse_color(color).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    Rgba([(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255])
}

/// The picture at the size of the screen.
pub fn fit(photo: Option<&DynamicImage>, set: &Wallpaper, (w, h): (u32, u32)) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, background(&set.color));
    let Some(photo) = photo.filter(|p| p.width() > 0 && p.height() > 0) else { return out };
    let (pw, ph) = photo.dimensions();
    let (kx, ky) = (f64::from(w) / f64::from(pw), f64::from(h) / f64::from(ph));
    let sized = |k: f64| {
        photo
            .resize_exact(((f64::from(pw) * k).round() as u32).max(1), ((f64::from(ph) * k).round() as u32).max(1), FilterType::Triangle)
            .to_rgba8()
    };
    let picture = match set.fit {
        Fit::Fill => sized(kx.max(ky)),
        Fit::Fit => sized(kx.min(ky)),
        Fit::Stretch => photo.resize_exact(w, h, FilterType::Triangle).to_rgba8(),
        Fit::Center | Fit::Tile => photo.to_rgba8(),
    };
    if set.fit == Fit::Tile {
        for y in (0..h).step_by(picture.height() as usize) {
            for x in (0..w).step_by(picture.width() as usize) {
                image::imageops::overlay(&mut out, &picture, i64::from(x), i64::from(y));
            }
        }
        return out;
    }
    let (dx, dy) = ((i64::from(w) - i64::from(picture.width())) / 2, (i64::from(h) - i64::from(picture.height())) / 2);
    image::imageops::overlay(&mut out, &picture, dx, dy);
    out
}

/// The brightest that glass lets through behind light text. See `shaders/soft.frag`.
const LIMIT: f64 = 158.0;

/// A small, soft copy. It is stretched when drawn, which nobody can see.
///
/// It is a little darker than the picture, or lighter for light colours, so that text on glass can
/// be read on any wallpaper. `iterum_ui::theme::LEAST_GLASS` counts on it.
pub fn blur(picture: &RgbaImage, passes: u32, size: f64, noise: f64, saturation: f64, dark: bool) -> RgbaImage {
    let small = image::imageops::resize(picture, (picture.width() / 6).max(1), (picture.height() / 6).max(1), FilterType::Triangle);
    let mut soft = image::imageops::blur(&small, (size * f64::from(passes) / 2.0) as f32);
    let mut seed = 0x9E37_79B9_u32;
    for p in soft.pixels_mut() {
        let grey = 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let grain = (f64::from(seed >> 24) / 255.0 - 0.5) * noise * 255.0;
        let shine = (grey * 1.06).min(255.0);
        for c in 0..3 {
            let v = (grey + (f64::from(p[c]) - grey) * saturation + grain).clamp(0.0, 255.0);
            let v = (v * 1.06).min(255.0);
            p[c] = if dark { v * LIMIT / shine.max(LIMIT) } else { 255.0 - (255.0 - v) * LIMIT / (255.0 - shine).max(LIMIT) }.round() as u8;
        }
    }
    soft
}

fn read(set: &Wallpaper, dark: bool) -> Option<DynamicImage> {
    let path = palette::file(set, dark)?;
    let open = || -> image::ImageResult<DynamicImage> { image::ImageReader::open(&path)?.with_guessed_format()?.decode() };
    open().inspect_err(|e| warn!("The wallpaper {} can't be shown: {e}", path.display())).ok()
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
    }

    pub fn arrived(&mut self, made: Made) {
        if made.round == self.round {
            self.waiting = self.waiting.saturating_sub(1);
            self.arrived.push(made);
        }
    }

    /// Every picture that was asked for has arrived.
    pub fn complete(&self) -> bool {
        self.waiting == 0
    }

    fn take_new(&mut self, renderer: &mut GlesRenderer) {
        for m in std::mem::take(&mut self.arrived) {
            if let Some(t) = upload(renderer, &m.picture) {
                self.pictures.insert(m.size, (Id::new(), t));
            }
            if let Some(t) = upload(renderer, &m.blurred) {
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
                if let Some((file, pixels)) = made.colors.take() {
                    state.picture_read(file, pixels);
                }
                state.drawing.wallpaper.arrived(made);
                state.redraw_all();
            }
        });
        if added.is_err() {
            return;
        }
        let (w, dark, windows, round) = (set.wallpaper.clone(), set.dark, set.windows.clone(), self.round);
        std::thread::spawn(move || {
            let photo = read(&w, dark);
            let ours = palette::names().any(|n| n == w.picture);
            let colors = photo
                .as_ref()
                .filter(|_| !ours)
                .and_then(|p| Some((palette::file(&w, dark)?, p.thumbnail(96, 96).to_rgb8().pixels().map(|p| p.0).collect())));
            let picture = fit(photo.as_ref(), &w, (size.0.max(1) as u32, size.1.max(1) as u32));
            let blurred = blur(&picture, windows.blur_passes, windows.blur_size, windows.blur_noise, windows.blur_saturation, dark);
            let _ = tell.send(Made { round, size, picture, blurred, colors });
        });
    }
}

#[cfg(test)]
mod tests {
    use image::GenericImage;

    use super::*;

    fn photo() -> DynamicImage {
        let mut p = DynamicImage::new_rgba8(40, 20);
        for x in 0..40 {
            for y in 0..20 {
                p.put_pixel(x, y, if x < 20 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
            }
        }
        p
    }

    #[test]
    fn only_pictures_that_were_asked_for_are_waited_for() {
        let made = |round, size| Made { round, size, picture: RgbaImage::new(1, 1), blurred: RgbaImage::new(1, 1), colors: None };
        let mut w = Wallpapers::default();
        w.clear();
        assert!(w.complete(), "nobody asked for one yet");
        w.asked.extend([(10, 10), (20, 20)]);
        w.waiting = 2;
        w.arrived(made(w.round, (10, 10)));
        assert!(!w.complete());
        w.arrived(made(w.round - 1, (20, 20)));
        assert!(!w.complete(), "one of the look before doesn't count");
        w.arrived(made(w.round, (20, 20)));
        assert!(w.complete());
    }

    #[test]
    fn every_fit_gives_the_size_of_the_screen() {
        for kind in [Fit::Fill, Fit::Fit, Fit::Stretch, Fit::Center, Fit::Tile] {
            for size in [(100, 100), (1, 1), (33, 7), (10, 200)] {
                let set = Wallpaper { fit: kind, color: "#00FF00".into(), ..Default::default() };
                assert_eq!(fit(Some(&photo()), &set, size).dimensions(), size, "{kind:?}");
            }
        }
        let at = |kind, x, y| {
            *fit(Some(&photo()), &Wallpaper { fit: kind, color: "#00FF00".into(), ..Default::default() }, (100, 100)).get_pixel(x, y)
        };
        assert_eq!(at(Fit::Fill, 0, 0)[0], 255, "covers the corner");
        assert_eq!(at(Fit::Fit, 0, 0), Rgba([0, 255, 0, 255]), "bars in the chosen colour");
        assert_eq!(at(Fit::Stretch, 99, 99)[2], 255);
        assert_eq!(at(Fit::Tile, 41, 0)[0], 255, "starts again");
        assert_eq!(*fit(None, &Wallpaper { color: "#010203".into(), ..Default::default() }, (2, 2)).get_pixel(1, 1), Rgba([1, 2, 3, 255]));
    }

    #[test]
    fn blur_is_soft_and_small() {
        let b = blur(&fit(Some(&photo()), &Wallpaper { fit: Fit::Stretch, ..Default::default() }, (600, 300)), 3, 4.0, 0.0, 1.0, true);
        assert_eq!(b.dimensions(), (100, 50));
        let middle = b.get_pixel(50, 25);
        assert!(middle[0] > 60 && middle[2] > 60, "the two colours run into each other: {middle:?}");
        assert!(b.pixels().all(|p| p[3] == 255));
        // Text on glass has to stay readable over any picture.
        for (white, dark) in [(255, true), (0, false)] {
            let b = blur(&RgbaImage::from_pixel(60, 60, Rgba([white, white, white, 255])), 3, 4.0, 0.5, 1.5, dark);
            assert!(b.pixels().all(|p| if dark { p[0] <= 160 } else { p[0] >= 95 }), "{:?}", b.get_pixel(3, 3));
        }
    }
}
