// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes a wallpaper ready for a screen: at its size, and as a soft copy for behind glass.
//!
//! Reading and scaling a large photo takes a slow PC more than a second. So the result is kept in
//! `~/.cache/iterum/wallpapers`, and the next login or change of look only has to read it.
//! [`boot`] draws the animation while the PC starts.
//! A crate of its own, so that it runs fast in test builds too.

pub mod boot;

use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, Rgba, RgbaImage};
use iterum_components::{Fit, Wallpaper, Windows, palette};

/// What is wanted.
#[derive(Clone, Debug)]
pub struct Wish {
    pub wallpaper: Wallpaper,
    pub dark: bool,
    pub size: (u32, u32),
    /// How soft the copy is.
    pub windows: Windows,
}

pub struct Ready {
    /// As large as the screen.
    pub picture: RgbaImage,
    pub blurred: RgbaImage,
    /// A small copy of a picture that isn't ours, to take colours from.
    pub colors: Option<(PathBuf, Vec<[u8; 3]>)>,
}

/// Counted up when the result for the same wish changes.
const FORMAT: u32 = 1;
const SIGN: &[u8; 8] = b"ITWALL1\n";
/// So many are kept: light and dark for a few screens and designs.
const KEEP: usize = 8;

/// Takes it from the cache, or makes it and puts it there.
pub fn make(wish: &Wish) -> Ready {
    make_in(folder().as_deref(), wish)
}

/// Makes it ready for later, without getting in the way of anything.
pub fn prepare(wish: &Wish) {
    let Some(folder) = folder() else { return };
    if name(wish).is_some_and(|n| !folder.join(n).exists()) {
        #[cfg(target_os = "linux")]
        let _ = rustix::process::setpriority_process(Some(rustix::thread::gettid()), 19);
        make_in(Some(&folder), wish);
    }
}

fn folder() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let cache = set.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?;
    Some(cache.join("iterum/wallpapers"))
}

/// A name that changes with everything the result depends on. `None` when there is no picture to read.
fn name(wish: &Wish) -> Option<String> {
    let path = palette::file(&wish.wallpaper, wish.dark)?;
    let about = std::fs::metadata(&path).ok()?;
    let changed = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let (w, b) = (&wish.wallpaper, &wish.windows);
    let mut h = std::hash::DefaultHasher::new();
    (FORMAT, env!("CARGO_PKG_VERSION"), &path, about.len(), changed, wish.dark, wish.size).hash(&mut h);
    format!("{:?} {} {} {} {} {}", w.fit, w.color, b.blur_passes, b.blur_size, b.blur_noise, b.blur_saturation).hash(&mut h);
    Some(format!("{:016x}", h.finish()))
}

fn make_in(folder: Option<&Path>, wish: &Wish) -> Ready {
    let kept = folder.and_then(|f| Some(f.join(name(wish)?)));
    let source = palette::file(&wish.wallpaper, wish.dark);
    let ours = palette::names().any(|n| n == wish.wallpaper.picture);
    if let Some((picture, blurred, colors)) = kept.as_deref().and_then(|p| load(p, wish.size)) {
        return Ready { picture, blurred, colors: source.filter(|_| !ours).map(|s| (s, colors)) };
    }
    let photo = read(&wish.wallpaper, wish.dark);
    let picture = fit(photo.as_ref(), &wish.wallpaper, (wish.size.0.max(1), wish.size.1.max(1)));
    let b = &wish.windows;
    let blurred = blur(&picture, b.blur_passes, b.blur_size, b.blur_noise, b.blur_saturation, wish.dark);
    let colors: Vec<[u8; 3]> = match &photo {
        Some(p) if !ours => p.thumbnail(96, 96).to_rgb8().pixels().map(|p| p.0).collect(),
        _ => vec![],
    };
    if let Some(p) = kept.filter(|_| photo.is_some()) {
        // Without it everything works too, only slower. Such as with a full disk.
        let _ = save(&p, &picture, &blurred, &colors);
    }
    Ready { picture, blurred, colors: source.filter(|_| !ours && photo.is_some()).map(|s| (s, colors)) }
}

fn save(path: &Path, picture: &RgbaImage, blurred: &RgbaImage, colors: &[[u8; 3]]) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    std::fs::create_dir_all(folder)?;
    // Half a file is never seen under the real name.
    let new = path.with_extension(format!("{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    let written = (|| {
        let mut f = std::fs::File::create(&new)?;
        f.write_all(SIGN)?;
        for n in [picture.width(), picture.height(), blurred.width(), blurred.height(), colors.len() as u32] {
            f.write_all(&n.to_le_bytes())?;
        }
        f.write_all(picture.as_raw())?;
        f.write_all(blurred.as_raw())?;
        f.write_all(colors.as_flattened())?;
        std::fs::rename(&new, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
        return written;
    }
    let mut all: Vec<_> =
        std::fs::read_dir(folder)?.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort();
    for (_, old) in all.iter().rev().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

type Kept = (RgbaImage, RgbaImage, Vec<[u8; 3]>);

fn load(path: &Path, size: (u32, u32)) -> Option<Kept> {
    let mut f = std::fs::File::open(path).ok()?;
    let length = f.metadata().ok()?.len();
    let mut head = [0_u8; 28];
    f.read_exact(&mut head).ok()?;
    let number = |i: usize| u32::from_le_bytes(head[8 + i * 4..12 + i * 4].try_into().expect("four bytes"));
    let (w, h, bw, bh, colors) = (number(0), number(1), number(2), number(3), number(4));
    let bytes = |w: u32, h: u32| u64::from(w) * u64::from(h) * 4;
    // Anything else is a damaged file. It is made again.
    if &head[..8] != SIGN || (w, h) != size || bw > w.max(1) || bh > h.max(1) || colors > 96 * 96 {
        return None;
    }
    if length != 28 + bytes(w, h) + bytes(bw, bh) + u64::from(colors) * 3 {
        return None;
    }
    let mut part = |n: u64| {
        let mut v = vec![0; n as usize];
        f.read_exact(&mut v).ok().map(|()| v)
    };
    let picture = RgbaImage::from_raw(w, h, part(bytes(w, h))?)?;
    let blurred = RgbaImage::from_raw(bw, bh, part(bytes(bw, bh))?)?;
    let colors = part(u64::from(colors) * 3)?.as_chunks::<3>().0.to_vec();
    Some((picture, blurred, colors))
}

fn background(color: &str) -> Rgba<u8> {
    let c = iterum_schema::parse_color(color).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    Rgba([(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255])
}

/// Scales a picture. A photo for a large screen takes the scaler of `image` twenty times as long as
/// reading it, which made a slow PC wait more than a second for its wallpaper.
fn scaled(photo: &DynamicImage, w: u32, h: u32) -> RgbaImage {
    use fast_image_resize::{FilterType as Filter, ResizeAlg, ResizeOptions, Resizer, images::Image};
    if photo.dimensions() == (w, h) {
        return photo.to_rgba8();
    }
    // Most photos have no opacity, and three values are faster than four.
    let small =
        if photo.color().has_alpha() { DynamicImage::ImageRgba8(photo.to_rgba8()) } else { DynamicImage::ImageRgb8(photo.to_rgb8()) };
    let kind = if photo.color().has_alpha() { fast_image_resize::PixelType::U8x4 } else { fast_image_resize::PixelType::U8x3 };
    let mut to = Image::new(w, h, kind);
    let how = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(Filter::Bilinear));
    if Resizer::new().resize(&small, &mut to, &how).is_ok() {
        let all = to.into_vec();
        let whole = if kind == fast_image_resize::PixelType::U8x4 {
            RgbaImage::from_raw(w, h, all)
        } else {
            image::RgbImage::from_raw(w, h, all).map(|p| DynamicImage::ImageRgb8(p).to_rgba8())
        };
        if let Some(p) = whole {
            return p;
        }
    }
    photo.resize_exact(w, h, FilterType::Triangle).to_rgba8()
}

/// The picture at the size of the screen.
pub fn fit(photo: Option<&DynamicImage>, set: &Wallpaper, (w, h): (u32, u32)) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, background(&set.color));
    let Some(photo) = photo.filter(|p| p.width() > 0 && p.height() > 0) else { return out };
    let (pw, ph) = photo.dimensions();
    let (kx, ky) = (f64::from(w) / f64::from(pw), f64::from(h) / f64::from(ph));
    let sized = |k: f64| scaled(photo, ((f64::from(pw) * k).round() as u32).max(1), ((f64::from(ph) * k).round() as u32).max(1));
    let picture = match set.fit {
        Fit::Fill => sized(kx.max(ky)),
        Fit::Fit => sized(kx.min(ky)),
        Fit::Stretch => scaled(photo, w, h),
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
    open().inspect_err(|e| eprintln!("The wallpaper {} can't be shown: {e}", path.display())).ok()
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
    fn the_second_time_it_comes_from_the_cache() {
        let t = std::env::temp_dir().join(format!("iterum-pictures-{}", std::process::id()));
        let (cache, file) = (t.join("cache"), t.join("photo.png"));
        std::fs::create_dir_all(&t).unwrap();
        photo().save(&file).unwrap();
        let wish = Wish {
            wallpaper: Wallpaper { picture: file.to_string_lossy().into_owned(), ..Default::default() },
            dark: true,
            size: (60, 30),
            windows: Windows::default(),
        };
        let first = make_in(Some(&cache), &wish);
        let kept: Vec<_> = std::fs::read_dir(&cache).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(kept.len(), 1);
        // A mark in the kept file shows that it was really used.
        let mut bytes = std::fs::read(&kept[0]).unwrap();
        bytes[28] = 77;
        std::fs::write(&kept[0], &bytes).unwrap();
        let again = make_in(Some(&cache), &wish);
        assert_eq!(again.picture.as_raw()[0], 77);
        assert_eq!((&again.blurred, &again.colors), (&first.blurred, &first.colors));
        assert_eq!(first.colors.as_ref().map(|(p, c)| (p.clone(), c.is_empty())), Some((file.clone(), false)));
        // A damaged one is made again, and so is everything for another wish or another picture.
        std::fs::write(&kept[0], &bytes[..bytes.len() - 1]).unwrap();
        assert_eq!(make_in(Some(&cache), &wish).picture, first.picture);
        for other in [Wish { dark: false, ..wish.clone() }, Wish { size: (30, 30), ..wish.clone() }] {
            assert_ne!(name(&other), name(&wish));
        }
        let before = name(&wish);
        DynamicImage::new_rgba8(9, 9).save(&file).unwrap();
        assert_ne!(name(&wish), before);
        for n in 1..=12 {
            make_in(Some(&cache), &Wish { size: (n, n), ..wish.clone() });
        }
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), KEEP, "old ones go");
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn without_a_picture_or_a_place_to_keep_it_there_is_still_a_colour() {
        let wish = Wish {
            wallpaper: Wallpaper { picture: "/nowhere.jpg".into(), color: "#010203".into(), ..Default::default() },
            dark: true,
            size: (4, 4),
            windows: Windows::default(),
        };
        let r = make_in(None, &wish);
        assert_eq!((*r.picture.get_pixel(1, 1), r.colors), (Rgba([1, 2, 3, 255]), None));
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
    fn scaling_gives_the_same_picture_as_before() {
        // A photo with fine and coarse parts, made smaller and larger, with and without opacity.
        let rgb = DynamicImage::ImageRgb8(image::RgbImage::from_fn(300, 200, |x, y| {
            image::Rgb([(x * 255 / 300) as u8, (y * 255 / 200) as u8, if (x / 9 + y / 7) % 2 == 0 { 230 } else { 20 }])
        }));
        for photo in [rgb.clone(), DynamicImage::ImageRgba8(rgb.to_rgba8())] {
            for (w, h) in [(75, 50), (131, 97), (450, 300), (1, 1), (300, 200)] {
                let (a, b) = (scaled(&photo, w, h), photo.resize_exact(w, h, FilterType::Triangle).to_rgba8());
                assert_eq!(a.dimensions(), (w, h));
                let most = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(most <= 3, "{w} x {h}: {most}");
            }
        }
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
