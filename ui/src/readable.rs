// SPDX-License-Identifier: GPL-3.0-or-later
//! "Always readable" (SPEC section 5.11): finds text that is hard to read in what the user chose, and corrects it as little
//! as needed.
//!
//! The theme itself always works out colours that can be read. What the user says for a single part or in CSS counts more,
//! and there it can go wrong.

use std::path::PathBuf;

use gtk::accessible::Property;
use gtk::prelude::*;
use iterum_components::PartLook;
use iterum_config::{Config, Error, Origin};
use iterum_css::{edit, value};
use iterum_schema::{Choice, parse_color};

use crate::theme::{self, Look};
use crate::{Live, tr};

/// What normal text needs (WCAG AA).
pub const NEEDED: f32 = 4.5;

/// Where the colours are, to change them.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    Css { file: PathBuf, selector: String, line: usize },
    Part(iterum_components::PartKind),
}

/// Text that is hard to read.
#[derive(Clone, Debug, PartialEq)]
pub struct Hard {
    pub at: At,
    /// Light and dark as a ratio, from 1 for the same to 21 for black on white.
    pub ratio: f32,
    /// The nearest colour that can be read there.
    pub better: String,
}

/// One colour on another, with what shines through.
fn over(top: &str, below: &str) -> Option<String> {
    let (a, b) = (parse_color(top)?, parse_color(below)?);
    let v = |i: usize| ((a[i] * a[3] + b[i] * (1.0 - a[3])) * 255.0).round() as u8;
    Some(format!("#{:02X}{:02X}{:02X}", v(0), v(1), v(2)))
}

/// How a text colour does on a background, and a better one when it is too close to it.
pub fn check(text: &str, back: &str, below: &str) -> Option<(f32, String)> {
    let back = over(back, below)?;
    let seen = over(text, &back)?;
    let ratio = theme::contrast_of(&seen, &back)?;
    if ratio >= NEEDED {
        return None;
    }
    let mut better = theme::readable(&seen, &back, NEEDED);
    // Some colours in the middle can't get far enough in one direction. Black or white always can.
    if theme::contrast_of(&better, &back).is_none_or(|r| r < NEEDED) {
        better = theme::text_on(&back).into();
    }
    Some((ratio, better))
}

/// Everything in the CSS and among the single parts that is hard to read.
pub fn all(c: &Config, look: &Look) -> Vec<Hard> {
    let colors = theme::colors(look);
    let get = |n: &str| colors.iter().find(|(k, _)| *k == n).map_or("#808080", |(_, v)| v.as_str()).to_string();
    let (below, text) = (get("surface"), get("text"));
    let mut out = vec![];
    for l in c.sheets().iter().filter(|l| l.origin == Origin::Css) {
        let vars = l.sheet.variables(c.situation());
        let variable =
            |n: &str| crate::own_css::variable(look, &colors, n).or_else(|| vars.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()));
        for r in l.sheet.now(c.situation()) {
            let said = |names: &[&str]| r.declarations.iter().rfind(|d| names.contains(&d.name.as_str()));
            let color = |d: Option<&iterum_css::Declaration>| {
                let v = value::resolve(&d?.value, look.dark, &variable)?;
                value::color(&v).or_else(|| value::gradient(&v).and_then(|(c, _)| c.first().cloned()))
            };
            let (front, back) = (said(&["color"]), said(&["background", "background-color"]));
            // Only what the rule says itself is known for sure. With one of the two, the other one is that of the theme.
            let Some(b) = color(back) else { continue };
            // Something nearly clear has the background of what it lies on.
            if parse_color(&b).is_none_or(|c| c[3] < 0.3) {
                continue;
            }
            let Some(f) = color(front).or_else(|| front.is_none().then(|| text.clone())) else { continue };
            if let Some((ratio, better)) = check(&f, &b, &below) {
                let line = front.or(back).map_or(r.line, |d| d.line);
                out.push(Hard { at: At::Css { file: r.file.clone(), selector: r.selectors.join(", "), line }, ratio, better });
            }
        }
    }
    for p in &look.parts.parts {
        let (Some(b), Some(f)) = (&p.color, &p.text) else { continue };
        if let Some((ratio, better)) = check(f, b, &below) {
            out.push(Hard { at: At::Part(p.part), ratio, better });
        }
    }
    out
}

/// Gives it the nearest colour that can be read.
pub fn correct(live: &Live, h: &Hard) -> Result<(), Error> {
    match &h.at {
        At::Css { file, selector, .. } => {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            let new = edit::set(&text, selector, "color", Some(&h.better));
            let file = file.clone();
            live.change(|c| c.write_css("Readable colours", &file, &new))
        }
        At::Part(kind) => {
            let mut parts: iterum_components::Parts = live.get();
            for p in parts.parts.iter_mut().filter(|p| p.part == *kind) {
                p.text = Some(h.better.clone());
            }
            let value = iterum_schema::records_to::<PartLook>(&parts.parts);
            live.set("parts", "part", Some(value))
        }
    }
}

/// A list of what is hard to read, each with a button that corrects it. Takes no room when all is well.
pub fn note(live: &Live) -> gtk::Box {
    let all_of_it = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let fill = {
        let (live, list) = (live.clone(), all_of_it.downgrade());
        move || {
            let Some(list) = list.upgrade() else { return };
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let look = theme::look(&live);
            let hard = live.with(|c| all(c, &look));
            list.set_visible(!hard.is_empty());
            for h in hard {
                let place = match &h.at {
                    At::Css { file, selector, line } => {
                        format!("{selector} ({}, {line})", file.file_name().unwrap_or_default().to_string_lossy())
                    }
                    At::Part(k) => tr(iterum_components::PartKind::OPTIONS.iter().find(|o| o.value == k.as_str()).map_or("", |o| o.title)),
                };
                let text = format!("{}: {place}", tr("This is hard to read"));
                let l = gtk::Label::builder().label(&text).xalign(0.0).wrap(true).hexpand(true).build();
                l.add_css_class("bad");
                let b = gtk::Button::builder().child(&gtk::Label::new(Some(&tr("Correct it")))).valign(gtk::Align::Center).build();
                b.update_property(&[Property::Label(&format!("{}: {place}", tr("Correct it")))]);
                let live = live.clone();
                b.connect_clicked(move |_| {
                    if let Err(e) = correct(&live, &h) {
                        eprintln!("{e}");
                    }
                });
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                line.append(&l);
                line.append(&b);
                list.append(&line);
            }
        }
    };
    fill();
    live.follow(&all_of_it, move |_| fill());
    all_of_it
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cant_be_read_gets_the_nearest_colour_that_can() {
        assert_eq!(check("#FFFFFF", "#000000", "#000000"), None);
        for (text, back) in
            [("#777777", "#808080"), ("#FF0000", "#00AA00"), ("#FFFF00", "#FFFFFF"), ("#000000", "#101010"), ("#808080", "#767676")]
        {
            let (ratio, better) = check(text, back, "#000000").unwrap();
            assert!(ratio < NEEDED, "{text} on {back}");
            assert!(theme::contrast_of(&better, back).unwrap() >= NEEDED, "{text} on {back}: {better}");
        }
        // Clear colours are mixed with what lies below.
        assert!(check("#FFFFFF", "#FFFFFF10", "#000000").is_none());
        assert!(check("#FFFFFF20", "#000000", "#000000").is_some());
    }
}
