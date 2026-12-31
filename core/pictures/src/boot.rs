// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the boot animation in the user's colours (SPEC section 5.8).
//!
//! `boot/build.py` makes the one in the repository, and this makes the user's own on their PC, where
//! there is no Python. A test compares both. The movement is in `boot/iterum.script`; [`frame`] is the
//! same movement for the preview in Settings.

use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use iterum_components::BootAnimation;
use iterum_schema::parse_color;

type Rgb = [u8; 3];

/// Pictures between circle and square. The script counts on it.
pub const STEPS: usize = 12;
/// One turn: the first part once, then the second again and again.
pub const INTRO: f64 = 1.4;
pub const LOOP: f64 = 2.6;

/// What the user chose, checked.
#[derive(Clone, Debug)]
pub struct Look {
    pub background: Rgb,
    pub foreground: Rgb,
    pub accent: Rgb,
    pub speed: f64,
    pub motion: bool,
    /// Instead of the name of the system.
    logo: Option<DynamicImage>,
}

fn light(c: Rgb) -> f64 {
    let l = c.map(|v| {
        let v = f64::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Look {
    /// Says in plain words what can't be used.
    pub fn new(set: &BootAnimation) -> Result<Self, String> {
        let color = |name: &str, text: &str| -> Result<Rgb, String> {
            let c = parse_color(text).ok_or_else(|| format!("{name}: \"{text}\" isn't a colour."))?;
            Ok([c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8))
        };
        let logo = match set.logo.trim() {
            "" | "default" => None,
            path => {
                let about = std::fs::metadata(path).map_err(|e| format!("The picture {path}: {e}"))?;
                if about.len() > 20_000_000 {
                    return Err(format!("The picture {path} is too large."));
                }
                Some(image::open(path).map_err(|e| format!("The picture {path}: {e}"))?)
            }
        };
        let look = Self {
            background: color("background", &set.background)?,
            foreground: color("foreground", &set.foreground)?,
            accent: color("accent", &set.accent)?,
            speed: set.speed,
            motion: set.motion && set.style != "still",
            logo,
        };
        if !(0.25..=4.0).contains(&look.speed) {
            return Err("The speed has to be from 0.25 to 4.".into());
        }
        // The question for the disk password is written in it.
        let c = contrast(look.background, look.foreground);
        if c < 4.5 {
            return Err(format!("The question for the disk password would be hard to read: the contrast is {c:.1}, and it needs 4.5."));
        }
        Ok(look)
    }
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [0, 1, 2].map(|i| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t).round() as u8)
}

/// How much of each point a rounded rectangle covers. `line` leaves only its edge.
fn shape(w: f64, h: f64, radius: f64, c: Rgb, line: Option<f64>) -> RgbaImage {
    // Halves go to the even number, as in Python.
    let (pw, ph) = (w.round_ties_even().max(1.0), h.round_ties_even().max(1.0));
    let covers = |x: f64, y: f64, less: f64| {
        let (hw, hh, r) = (pw / 2.0 - less, ph / 2.0 - less, (radius - less).max(0.0));
        let (dx, dy) = ((x - pw / 2.0).abs() - hw + r, (y - ph / 2.0).abs() - hh + r);
        let far = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
        (0.5 - far).clamp(0.0, 1.0)
    };
    RgbaImage::from_fn(pw as u32, ph as u32, |x, y| {
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let a = covers(x, y, 0.0) - line.map_or(0.0, |l| covers(x, y, l));
        Rgba([c[0], c[1], c[2], (a * 255.0).round() as u8])
    })
}

/// The name of the system in the user's colour, or their own picture.
fn word(look: &Look, name: &DynamicImage, u: f64) -> RgbaImage {
    let sized = |p: &DynamicImage, w: f64, h: f64| {
        p.resize_exact((w.round_ties_even() as u32).max(1), (h.round_ties_even() as u32).max(1), FilterType::Lanczos3).to_rgba8()
    };
    if let Some(p) = &look.logo {
        let k = (130.0 * u / f64::from(p.width())).min(40.0 * u / f64::from(p.height()));
        return sized(p, f64::from(p.width()) * k, f64::from(p.height()) * k);
    }
    let h = (22.0 * u).round_ties_even();
    let mut out = sized(name, f64::from(name.width()) * h / f64::from(name.height()), h);
    for p in out.pixels_mut() {
        p.0 = [look.foreground[0], look.foreground[1], look.foreground[2], p[3]];
    }
    out
}

/// Every picture the script uses, by name. `u` is how many points one unit of the logo has.
pub fn pictures(look: &Look, name: &DynamicImage, u: f64) -> Vec<(String, RgbaImage)> {
    let (bg, fg, accent) = (look.background, look.foreground, look.accent);
    let mut all = vec![
        ("thick".to_string(), shape(14.0 * u, 48.0 * u, 2.5 * u, fg, None)),
        ("thin".into(), shape(6.0 * u, 48.0 * u, 2.0 * u, fg, None)),
        ("circle".into(), shape(15.0 * u, 15.0 * u, 7.5 * u, fg, None)),
        ("bullet".into(), shape(4.0 * u, 4.0 * u, 2.0 * u, fg, None)),
        ("field".into(), shape(130.0 * u, 16.0 * u, 4.0 * u, mix(bg, fg, 0.55), Some(0.6 * u))),
        ("track".into(), shape(130.0 * u, 2.0 * u, u, mix(bg, fg, 0.25), None)),
        ("fill".into(), shape(130.0 * u, 2.0 * u, u, accent, None)),
        ("word".into(), word(look, name, u)),
    ];
    for i in 0..=STEPS {
        let t = i as f64 / STEPS as f64;
        let side = (15.0 - t) * u;
        all.push((format!("change-{i}"), shape(side, side, (7.5 - 5.0 * t) * u, mix(fg, accent, t), None)));
    }
    all
}

/// Writes a complete theme for Plymouth. `source` has the name of the system, the script and the description.
pub fn write(look: &Look, source: &Path, out: &Path, install_dir: &str) -> Result<(), String> {
    let bad = |p: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", p.display());
    let read = |n: &str| std::fs::read_to_string(source.join(n)).map_err(|e| bad(&source.join(n), &e));
    let file = source.join("wordmark.png");
    let name = image::open(&file).map_err(|e| bad(&file, &e))?;
    std::fs::create_dir_all(out).map_err(|e| bad(out, &e))?;
    for (size, u) in [("1x", 2.5), ("2x", 5.0)] {
        for (key, p) in pictures(look, &name, u) {
            let to = out.join(format!("{key}-{size}.png"));
            p.save(&to).map_err(|e| bad(&to, &e))?;
        }
    }
    // Plymouth rounds colours down, so aim for the middle of each step.
    let mut head = String::new();
    for (p, c) in [("bg", look.background), ("fg", look.foreground)] {
        for (n, v) in ["r", "g", "b"].iter().zip(c) {
            head += &format!("{p}_{n} = {:.4};\n", ((f64::from(v) + 0.5) / 255.0).min(1.0));
        }
    }
    head += &format!("speed = {:?};\nmotion = {};\n", look.speed, u8::from(look.motion));
    for (n, text) in
        [("iterum.script", head + &read("iterum.script")?), ("iterum.plymouth", read("iterum.plymouth")?.replace("@DIR@", install_dir))]
    {
        std::fs::write(out.join(n), text).map_err(|e| bad(&out.join(n), &e))?;
    }
    Ok(())
}

/// One picture of a frame: its name, the middle in units of the logo, its size and how solid it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub scale: (f64, f64),
    pub alpha: f64,
}

/// What is shown at a moment, in seconds. The logo is 64 units large.
pub fn frame(at: f64) -> Vec<Piece> {
    let part = |t: f64, start: f64, length: f64| ((t - start) / length).clamp(0.0, 1.0);
    let out = |p: f64| 1.0 - (1.0 - p).powi(3);
    let both = |p: f64| p * p * (3.0 - 2.0 * p);
    let bump = |p: f64| 4.0 * p * (1.0 - p);
    let piece = |name: &str, x: f64, y: f64, scale: (f64, f64)| Piece { name: name.into(), x, y, scale, alpha: 1.0 };
    let again = |p: f64| {
        let e = both(p);
        (p > 0.0 && p < 1.0).then(|| piece(&format!("change-{}", (e * STEPS as f64) as usize), 49.0, 20.5 + 23.0 * e, (1.0, 1.0)))
    };
    let square = |land: f64| piece(&format!("change-{STEPS}"), 49.0, 43.5, (1.0 + 0.16 * bump(land), 1.0 + 0.16 * bump(land)));
    let mut all = Vec::new();
    let word = |shown: f64| Piece { alpha: shown, ..piece("word", 32.0, 89.0 + (1.0 - shown) * 4.0, (1.0, 1.0)) };
    if at < INTRO {
        all.push(piece("thick", 15.0, 32.0, (1.0, out(part(at, 0.0, 0.4)))));
        all.push(piece("thin", 31.0, 32.0, (1.0, out(part(at, 0.1, 0.4)))));
        if at >= 1.06 {
            all.push(square(part(at, 1.06, 0.26)));
        }
        all.extend(again(part(at, 0.62, 0.44)));
        let pop = out(part(at, 0.32, 0.24));
        all.push(piece("circle", 49.0, 20.5, (pop, pop)));
        all.push(word(out(part(at, 0.8, 0.5))));
    } else {
        let t = (at - INTRO) % LOOP;
        all.push(piece("thick", 15.0, 32.0, (1.0, 1.0)));
        all.push(piece("thin", 31.0, 32.0, (1.0, 1.0)));
        all.push(square(part(t, 1.2, 0.26)));
        all.extend(again(part(t, 0.7, 0.5)));
        let push = 1.0 - 0.12 * bump(part(t, 0.6, 0.24));
        all.push(piece("circle", 49.0, 20.5, (push, push)));
        all.push(word(1.0));
    }
    all.retain(|p| p.scale.0 >= 0.03 && p.scale.1 >= 0.03);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boot")
    }

    fn source(name: &str) -> std::path::PathBuf {
        let t = std::env::temp_dir().join(format!("iterum-boot-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        for (from, to) in
            [("assets/wordmark.png", "wordmark.png"), ("iterum.script", "iterum.script"), ("iterum.plymouth", "iterum.plymouth")]
        {
            std::fs::copy(folder().join(from), t.join(to)).unwrap();
        }
        t
    }

    #[test]
    fn it_is_the_same_as_the_one_from_the_repository() {
        let t = source("same");
        let (out, theirs) = (t.join("out"), t.join("theirs"));
        // The original, made by its own program. It needs Python with Pillow, as tools/setup-dev.sh installs it.
        let python = if cfg!(windows) { "python" } else { "python3" };
        let made = std::process::Command::new(python).arg(folder().join("build.py")).arg("--out").arg(&theirs).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        write(&Look::new(&BootAnimation::default()).unwrap(), &t, &out, "/usr/share/plymouth/themes/iterum").unwrap();
        let mut n = 0;
        for e in std::fs::read_dir(&theirs).unwrap().flatten() {
            let mine = out.join(e.file_name());
            assert!(mine.exists(), "{:?} is missing", e.file_name());
            if e.path().extension().is_some_and(|x| x == "png") {
                let (a, b) = (image::open(e.path()).unwrap().to_rgba8(), image::open(&mine).unwrap().to_rgba8());
                assert_eq!(a.dimensions(), b.dimensions(), "{:?}", e.file_name());
                let off: u64 = a.pixels().zip(b.pixels()).map(|(a, b)| u64::from(a[3].abs_diff(b[3]))).sum();
                assert!(off / u64::from(a.width() * a.height()) <= 6, "{:?} covers something else", e.file_name());
                let middle = (a.width() / 2, a.height() / 2);
                if a.get_pixel(middle.0, middle.1)[3] > 200 {
                    assert!(
                        (0..3).all(|i| a.get_pixel(middle.0, middle.1)[i].abs_diff(b.get_pixel(middle.0, middle.1)[i]) <= 2),
                        "{:?}",
                        e.file_name()
                    );
                }
                n += 1;
            } else {
                let read = |p: &Path| {
                    std::fs::read_to_string(p)
                        .unwrap()
                        .replace("\r\n", "\n")
                        .lines()
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                assert!(read(&e.path()) == read(&mine), "{:?} is different", e.file_name());
            }
        }
        assert_eq!(n, 2 * (8 + STEPS + 1));
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn what_nobody_could_read_is_refused() {
        let look = |f: fn(&mut BootAnimation)| {
            let mut b = BootAnimation::default();
            f(&mut b);
            Look::new(&b)
        };
        assert!(look(|b| b.foreground = "#333333".into()).unwrap_err().contains("disk password"));
        assert!(look(|b| b.accent = "red-ish".into()).is_err());
        assert!(look(|b| b.logo = "/nowhere.png".into()).is_err());
        assert!(look(|b| b.speed = 9.0).is_err());
        assert!(!look(|b| b.style = "still".into()).unwrap().motion);
    }

    #[test]
    fn a_picture_of_ones_own_takes_the_place_of_the_name() {
        let t = source("logo");
        RgbaImage::from_pixel(300, 100, Rgba([10, 200, 30, 255])).save(t.join("mine.png")).unwrap();
        let set = BootAnimation { logo: t.join("mine.png").to_string_lossy().into_owned(), ..Default::default() };
        let name = image::open(t.join("wordmark.png")).unwrap();
        let all = pictures(&Look::new(&set).unwrap(), &name, 2.5);
        let word = &all.iter().find(|(n, _)| n == "word").unwrap().1;
        assert_eq!((word.height(), word.get_pixel(50, 50).0), (100, [10, 200, 30, 255]));
        assert_eq!(word.width(), 300);
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn the_preview_moves_like_the_script() {
        let names = |t: f64| frame(t).iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert!(frame(0.0).iter().all(|p| p.name == "word" && p.alpha == 0.0), "{:?}", names(0.0));
        assert_eq!(names(1.39), ["thick", "thin", "change-12", "circle", "word"]);
        let falling = frame(INTRO + 0.95);
        let dot = &falling[3];
        assert!(dot.name.starts_with("change-") && dot.y > 25.0 && dot.y < 40.0, "{falling:?}");
        assert_eq!(names(INTRO + 0.2), names(INTRO + 0.2 + LOOP), "again and again");
        // The numbers of the script itself.
        let script = std::fs::read_to_string(folder().join("iterum.script")).unwrap();
        for line in ["STEPS = 12;", "INTRO = 1.4;", "LOOP = 2.6;", "play_again(part(t, 0.7, 0.5));", "play_again(part(t, 0.62, 0.44));"] {
            assert!(script.contains(line), "{line}");
        }
    }
}
