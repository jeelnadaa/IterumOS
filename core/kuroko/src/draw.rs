// SPDX-License-Identifier: GPL-3.0-or-later
//! What is drawn on top of the screen (SPEC section 14, "What it draws on the screen"). Places are counted from the corner
//! of what a program draws in its window, so that a drawing can move along with it.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shape {
    /// Around a thing.
    #[default]
    Circle,
    Box,
    /// Points at it.
    Arrow,
    /// Lies on it, and lets it shine through.
    Highlight,
    /// Through the points, such as under a word.
    Line,
    /// Only words.
    Words,
}

/// Left, top, width and height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area(pub f64, pub f64, pub f64, pub f64);

impl Area {
    pub fn middle(self) -> (f64, f64) {
        (self.0 + self.2 / 2.0, self.1 + self.3 / 2.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    /// To move it later.
    pub number: u64,
    pub window: u64,
    pub shape: Shape,
    pub area: Area,
    /// Where an arrow comes from, or the points of a line. Empty for a place that fits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<(f64, f64)>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// `#ff0000`, or empty for the colour of the design.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
}

/// `#f80`, `#ff8800` or one of the names that everybody uses. Nothing for anything else, so that no text of a model gets
/// into a place where it could mean something.
pub fn color(text: &str) -> Option<(f32, f32, f32)> {
    let t = text.trim().to_lowercase();
    let hex = match t.as_str() {
        "red" | "rot" | "rojo" => "e5484d",
        "green" | "grün" | "verde" => "30a46c",
        "blue" | "blau" | "azul" => "3b82f6",
        "yellow" | "gelb" | "amarillo" => "f5d90a",
        "orange" | "naranja" => "f76b15",
        "pink" | "rosa" => "e93d82",
        "purple" | "lila" | "violett" | "morado" => "8e4ec6",
        "white" | "weiß" | "blanco" => "ffffff",
        "black" | "schwarz" | "negro" => "000000",
        t => t.strip_prefix('#')?,
    };
    let long: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
    if long.len() != 6 || !long.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(&long[i..i + 2], 16).ok().map(|v| f32::from(v) / 255.0);
    Some((n(0)?, n(2)?, n(4)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_and_nothing_else() {
        assert_eq!(color("#fff"), Some((1.0, 1.0, 1.0)));
        assert_eq!(color(" #FF0000 "), Some((1.0, 0.0, 0.0)));
        assert_eq!(color("Gelb"), color("yellow"));
        for bad in ["", "#", "#ff", "#ff00zz", "url(x)", "#ffffffff", "#äöü"] {
            assert_eq!(color(bad), None, "{bad}");
        }
    }
}
