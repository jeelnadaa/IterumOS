// SPDX-License-Identifier: GPL-3.0-or-later
//! Colours that come from the wallpaper (SPEC section 4, "Wallpapers").
//!
//! The nine wallpapers of a fresh install have colours chosen by hand. For any other picture
//! they are worked out from its most colourful part.

use std::path::{Path, PathBuf};

use iterum_schema::parse_color;

use crate::{Theme, Wallpaper, tr_later};

/// The word that stands for "take it from the picture" in `theme.accent`.
pub const FROM_WALLPAPER: &str = "wallpaper";
/// The word that stands for the accent colour in borders.
pub const ACCENT: &str = "accent";
const FOLDER: &str = "/usr/share/iterum/wallpapers";

/// Colours for one picture, in light or dark.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    pub accent: String,
    /// The frame around the desktop in the IterumOS design, and its text.
    pub frame: String,
    pub frame_text: String,
    /// Windows.
    pub surface: String,
    pub icons: [String; 4],
}

struct Built {
    name: &'static str,
    accent: &'static str,
    /// `(frame, its text, surface)`
    dark: (&'static str, &'static str, &'static str),
    light: (&'static str, &'static str, &'static str),
    icons: [&'static str; 4],
}

const COOL: [&str; 4] = ["#2F6FB5", "#4A62C4", "#2B8A93", "#7A5CB8"];
const WARM: [&str; 4] = ["#C2553A", "#B0762A", "#8A5A86", "#3F7F86"];

/// In the order Settings shows them: cool, warm, instruments.
#[rustfmt::skip]
const BUILT: [Built; 9] = [
    Built { name: "silk", accent: "#74B8FF", dark: ("#101928", "#F1F1F4", "#1A283D"), light: ("#253E65", "#F8F7FA", "#FEFDFC"), icons: COOL },
    Built { name: "snow", accent: "#8FD3E8", dark: ("#121F26", "#F1F1F4", "#1D2F39"), light: ("#2C4C5E", "#F8F7FA", "#FEFDFC"), icons: COOL },
    Built { name: "moonrise", accent: "#A9B8FF", dark: ("#101328", "#F1F1F4", "#1A1F3D"), light: ("#252D65", "#F8F7FA", "#FEFDFC"), icons: COOL },
    Built { name: "apricot", accent: "#FFB08A", dark: ("#261712", "#F1F1F4", "#39231D"), light: ("#5E392C", "#F8F7FA", "#FEFDFC"), icons: WARM },
    Built { name: "dune", accent: "#F0B878", dark: ("#261A12", "#F1F1F4", "#39281D"), light: ("#5E402C", "#F8F7FA", "#FEFDFC"), icons: WARM },
    Built { name: "evening", accent: "#FF9F78", dark: ("#251319", "#F1F1F4", "#381F27"), light: ("#5B2F3E", "#F8F7FA", "#FEFDFC"), icons: WARM },
    Built { name: "cello", accent: "#FF7A5A", dark: ("#0D2B31", "#F3ECE1", "#13373F"), light: ("#1A5763", "#F8F3EA", "#FFFDFA"), icons: ["#C8452E", "#B67A1E", "#2F7F7C", "#A34D63"] },
    Built { name: "piano", accent: "#FF9DB5", dark: ("#121B4E", "#EFF0FB", "#1B2665"), light: ("#2940AD", "#F4F5FF", "#FDFDFF"), icons: ["#C93F68", "#3F63D8", "#2B8A86", "#8A55C4"] },
    Built { name: "horn", accent: "#F2BD45", dark: ("#0F3024", "#F1EFE2", "#153F2F"), light: ("#1C6044", "#F6F5EA", "#FEFEFA"), icons: ["#B9661C", "#B0453A", "#2F8A5B", "#3A7F94"] },
];

/// Names of the wallpapers that come with the system.
pub fn names() -> impl Iterator<Item = &'static str> {
    BUILT.iter().map(|b| b.name)
}

fn built(picture: &str) -> Option<&'static Built> {
    BUILT.iter().find(|b| b.name == picture)
}

/// The file of a wallpaper. A name such as `silk` has one for light and one for dark.
pub fn file(set: &Wallpaper, dark: bool) -> Option<PathBuf> {
    if set.picture.is_empty() {
        return None;
    }
    if built(&set.picture).is_some() {
        let folder = std::env::var_os("ITERUM_WALLPAPERS").map_or_else(|| FOLDER.into(), PathBuf::from);
        return Some(folder.join(format!("{}-{}.jpg", set.picture, if dark { "dark" } else { "light" })));
    }
    Some(match set.picture.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None => PathBuf::from(&set.picture),
    })
}

fn rgb(h: f32, s: f32, l: f32) -> String {
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        let v = l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).round() as u8
    };
    format!("#{:02X}{:02X}{:02X}", f(0.0), f(8.0), f(4.0))
}

/// Hue from 0 to 360, saturation and lightness from 0 to 1.
fn hsl([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = (f32::midpoint(most, least), most - least);
    if d < 1e-4 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if most == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if most == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s.min(1.0), l)
}

/// Works colours out from the pixels of a picture. A small copy of it is enough.
pub fn from_pixels(pixels: impl Iterator<Item = [u8; 3]>, dark: bool) -> Palette {
    // How much colour there is in each of 24 directions. Grey, black and white say nothing.
    let mut parts = [(0.0_f32, 0.0_f32, 0.0_f32); 24];
    let (mut all, mut colourful) = (0.0, 0.0);
    for p in pixels {
        let (h, s, l) = hsl(p.map(|v| f32::from(v) / 255.0));
        let weight = s * (1.0 - (2.0 * l - 1.0).abs());
        all += 1.0;
        colourful += weight;
        let at = &mut parts[(h / 15.0) as usize % 24];
        // Angles are added as directions, so that 359 and 1 give 0.
        at.0 += weight;
        at.1 += weight * h.to_radians().cos();
        at.2 += weight * h.to_radians().sin();
    }
    let best = parts.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    if all == 0.0 || colourful / all < 0.02 {
        // A picture without colour gets the amber of the logo.
        let grey = |l| rgb(0.0, 0.0, l);
        return Palette {
            accent: "#F2B01E".into(),
            frame: grey(if dark { 0.1 } else { 0.24 }),
            frame_text: "#F4F6F9".into(),
            surface: grey(if dark { 0.15 } else { 0.995 }),
            icons: COOL.map(Into::into),
        };
    }
    let h = best.2.atan2(best.1).to_degrees().rem_euclid(360.0);
    let warm = !(75.0..330.0).contains(&h);
    Palette {
        accent: rgb(h, 0.9, 0.72),
        frame: rgb(h, 0.42, if dark { 0.11 } else { 0.27 }),
        frame_text: "#F6F6F8".into(),
        surface: if dark { rgb(h, 0.38, 0.17) } else { rgb(h, 0.4, 0.99) },
        icons: if warm { WARM } else { COOL }.map(Into::into),
    }
}

/// The colours of the chosen wallpaper. `read` opens a picture that isn't ours and gives its pixels.
pub fn palette(set: &Wallpaper, dark: bool, read: impl FnOnce(&Path) -> Option<Vec<[u8; 3]>>) -> Palette {
    if let Some(b) = built(&set.picture) {
        let (frame, text, surface) = if dark { b.dark } else { b.light };
        return Palette {
            accent: b.accent.into(),
            frame: frame.into(),
            frame_text: text.into(),
            surface: surface.into(),
            icons: b.icons.map(Into::into),
        };
    }
    let pixels = file(set, dark).and_then(|f| read(&f)).unwrap_or_else(|| {
        let c = parse_color(&set.color).unwrap_or([0.0; 4]);
        vec![[(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8]]
    });
    from_pixels(pixels.into_iter(), dark)
}

/// What a look is made of: settings by part and name.
type Settings = Vec<(&'static str, &'static str, iterum_schema::Value)>;

/// Six looks that go with a picture: their names, the colours to show for them, and their settings. Text stays readable in
/// all of them, because the theme works out what lies on a colour.
pub fn six(p: &Palette) -> Vec<(&'static str, Vec<String>, Settings)> {
    use iterum_schema::{Gradient, Value};
    let c = parse_color(&p.accent).unwrap_or([0.95, 0.69, 0.12, 1.0]);
    let (h, s, l) = hsl([c[0], c[1], c[2]]);
    let text = |t: &str| Value::Text(t.into());
    let border = |colors: &[&str]| Value::Gradient(Gradient { colors: colors.iter().map(ToString::to_string).collect(), angle: 45 });
    let (calm, strong) = (rgb(h, s * 0.35, l.clamp(0.55, 0.72)), rgb(h, 1.0, 0.6));
    // Across the circle of colours, but not as loud as the first one.
    let second = rgb((h + 180.0) % 360.0, (s * 0.85).max(0.5), 0.66);
    let base = |scheme: &str, material: &str, accent: &str, corners: i64| -> Settings {
        vec![
            ("theme", "scheme", text(scheme)),
            ("theme", "material", text(material)),
            ("theme", "accent", text(accent)),
            ("theme", "corners", Value::Int(corners)),
            ("windows", "border-active", border(&[accent])),
        ]
    };
    let mut two = base("dark", "glass", &p.accent, 14);
    two[4].2 = border(&[&p.accent, &second]);
    vec![
        (tr_later("Calm"), vec![calm.clone()], base("dark", "glass", &calm, 16)),
        (tr_later("Strong"), vec![strong.clone()], base("dark", "flat", &strong, 6)),
        (tr_later("Light"), vec!["#FAFBFD".into(), p.accent.clone()], base("light", "glass", &p.accent, 14)),
        (tr_later("Dark"), vec!["#12161C".into(), p.accent.clone()], base("dark", "plain", &p.accent, 8)),
        (tr_later("One colour"), vec![p.surface.clone()], base("dark", "flat", &p.accent, 10)),
        (tr_later("Two colours"), vec![p.accent.clone(), second], two),
    ]
}

/// The icon theme whose flat icons have these colours. `brand/build_icons.py` makes one for each.
pub fn icon_theme(p: &Palette) -> &'static str {
    let is = |set: &[&str; 4]| p.icons.iter().zip(set).all(|(a, b)| a.eq_ignore_ascii_case(b));
    if is(&COOL) {
        return "Iterum-cool";
    }
    match BUILT.iter().find(|b| is(&b.icons)).map(|b| b.name) {
        Some("cello") => "Iterum-cello",
        Some("piano") => "Iterum-piano",
        Some("horn") => "Iterum-horn",
        _ => "Iterum-warm",
    }
}

impl Theme {
    /// With a real colour in `accent`.
    pub fn with(mut self, p: &Palette) -> Self {
        if self.accent == FROM_WALLPAPER {
            self.accent.clone_from(&p.accent);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue(c: &str) -> f32 {
        let c = parse_color(c).unwrap();
        hsl([c[0], c[1], c[2]]).0
    }

    #[test]
    fn six_looks_that_differ_from_each_other_and_are_allowed() {
        use iterum_config::{Config, Paths};
        let c = Config::load(Paths { themes: vec![], user: "/none".into(), state: "/none".into() }, crate::all());
        for p in [Palette { accent: "#74B8FF".into(), ..Palette::default() }, Palette { accent: "#F2B01E".into(), ..Palette::default() }] {
            let all = six(&p);
            assert_eq!(all.len(), 6);
            for (i, (name, dots, set)) in all.iter().enumerate() {
                assert!(!dots.is_empty() && !all[i + 1..].iter().any(|o| o.2 == *set), "{name}");
                for (part, key, v) in set {
                    assert_eq!(c.find(part, key).unwrap().1.check(v.clone()).as_ref(), Ok(v), "{name}: {part}.{key}");
                }
            }
        }
    }

    #[test]
    fn our_wallpapers_have_colours_and_two_files() {
        assert_eq!(names().count(), 9);
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../brand/wallpapers");
        for name in names() {
            let set = Wallpaper { picture: name.into(), ..Wallpaper::default() };
            for dark in [true, false] {
                let f = file(&set, dark).unwrap();
                assert!(folder.join(f.file_name().unwrap()).is_file(), "{} is missing", f.display());
                let p = palette(&set, dark, |_| panic!("needs no reading"));
                assert!(
                    [&p.accent, &p.frame, &p.frame_text, &p.surface].into_iter().chain(&p.icons).all(|c| parse_color(c).is_some()),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn colours_come_from_the_colourful_part() {
        // Mostly grey, some blue, one red dot.
        let picture = |n: usize| {
            (0..n).map(|i| {
                if i == 0 {
                    [255, 0, 0]
                } else if i % 5 == 0 {
                    [30, 90, 200]
                } else {
                    [120, 120, 120]
                }
            })
        };
        let p = from_pixels(picture(400), true);
        assert!((hue(&p.accent) - 219.0).abs() < 4.0, "{}", hue(&p.accent));
        assert!((hue(&p.frame) - hue(&p.accent)).abs() < 6.0);
        // Red lies at both ends of the circle.
        let red = from_pixels([[200, 20, 26], [200, 26, 20], [200, 20, 24], [200, 24, 20]].into_iter().cycle().take(100), true);
        assert!(!(12.0..348.0).contains(&hue(&red.accent)), "{}", hue(&red.accent));
    }

    #[test]
    fn a_picture_without_colour_or_that_cannot_be_read_still_works() {
        assert_eq!(from_pixels(std::iter::repeat_n([90, 90, 90], 50), true).accent, "#F2B01E");
        assert_eq!(from_pixels(std::iter::empty(), false).accent, "#F2B01E");
        let set = Wallpaper { picture: "/nowhere.png".into(), color: "#204080".into(), ..Wallpaper::default() };
        assert!((hue(&palette(&set, true, |_| None).accent) - 220.0).abs() < 3.0);
    }

    #[test]
    fn every_palette_has_icons_in_its_colours() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../brand/icons");
        for name in names() {
            let p = palette(&Wallpaper { picture: name.into(), ..Wallpaper::default() }, true, |_| None);
            let file = folder.join(icon_theme(&p)).join("apps/scalable/firefox.svg");
            let svg = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            assert!(svg.to_uppercase().contains(&p.icons[0].to_uppercase()), "{name} wants {:?}, {} has others", p.icons, file.display());
        }
        assert_eq!(icon_theme(&from_pixels(std::iter::repeat_n([200, 40, 30], 9), true)), "Iterum-warm");
    }

    #[test]
    fn an_own_accent_stays() {
        let p = from_pixels(std::iter::repeat_n([0, 200, 0], 9), true);
        assert_eq!(Theme { accent: "#123456".into(), ..Theme::default() }.with(&p).accent, "#123456");
        assert_eq!(Theme { accent: FROM_WALLPAPER.into(), ..Theme::default() }.with(&p).accent, p.accent);
    }
}
