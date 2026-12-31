// SPDX-License-Identifier: GPL-3.0-or-later
//! What the user chose for single parts, as rules for GTK. They come after all others.

use iterum_components::{PartKind, PartLook, Parts};
use iterum_schema::{Choice, parse_color};

/// Where a part is: its shape and text, and what has its colour.
fn names(kind: PartKind) -> (&'static str, &'static str) {
    match kind {
        PartKind::Button => {
            ("button:not(.flat), button.suggested-action", "button:not(.flat):not(.suggested-action):not(.destructive-action)")
        }
        PartKind::Field => ("entry, spinbutton", "entry, spinbutton"),
        PartKind::Switch => ("switch, switch > slider", "switch:checked"),
        PartKind::Check => ("check", "check:checked, check:indeterminate, radio:checked, radio:indeterminate"),
        PartKind::Slider => ("scale > trough > slider", "scale > trough > slider"),
        PartKind::Progress => {
            ("progressbar > trough, progressbar > trough > progress", "progressbar > trough > progress, levelbar > trough > block.filled")
        }
        PartKind::List => (
            "row, listview > row, columnview > listview > row",
            "row:selected, listview > row:selected, columnview > listview > row:selected",
        ),
        PartKind::Menu => ("popover > contents, menu", "popover > contents, menu"),
        PartKind::Tab => (
            "notebook > header > tabs > tab, .seg button, tabbar tab",
            "notebook > header > tabs > tab:checked, .seg button:checked, tabbar tab:selected",
        ),
        PartKind::Card => (".card, list.boxed-list", ".card, list.boxed-list"),
        PartKind::Tooltip => ("tooltip", "tooltip"),
        PartKind::ScrollBar => ("scrollbar slider", "scrollbar slider"),
        PartKind::TitleRow => ("headerbar, .head", "headerbar, .head"),
        PartKind::Heading => (".title, .heading, .large-title, .title-1, .title-2, .title-3, .title-4", ""),
    }
}

/// A font by its name, without anything that could end the rule.
fn font(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '"' | '\\' | ';' | '{' | '}' | '\n')).collect()
}

fn color(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|c| parse_color(c).is_some())
}

pub fn css(parts: &Parts) -> String {
    let mut out = String::new();
    for p in &parts.parts {
        let (shape, colored) = names(p.part);
        let own = rules(p);
        if !own.is_empty() {
            out.push_str(&format!("{shape} {{ {own}}}\n"));
        }
        if let (Some(c), false) = (color(&p.color), colored.is_empty()) {
            let text = color(&p.text).unwrap_or_else(|| crate::theme::text_on(c));
            out.push_str(&format!("{colored} {{ background-color: {c}; background-image: none; color: {text}; }}\n"));
        }
    }
    out
}

fn rules(p: &PartLook) -> String {
    let mut r = String::new();
    let mut add = |line: String| {
        r.push_str(&line);
        r.push(' ');
    };
    if let Some(c) = color(&p.text) {
        add(format!("color: {c};"));
    }
    if let Some(n) = p.corners {
        add(format!("border-radius: {n}px;"));
    }
    if let Some(n) = p.space {
        // Twice as much at the sides, as everywhere in the designs.
        add(format!("padding: {n}px {}px;", n * 2));
    }
    if let Some(n) = p.border {
        add(format!("border: {n}px solid {};", color(&p.border_color).unwrap_or("currentColor")));
    } else if let Some(c) = color(&p.border_color) {
        add(format!("border: 1px solid {c};"));
    }
    if let Some(f) = p.font.as_deref().map(font).filter(|f| !f.trim().is_empty()) {
        add(format!("font-family: \"{f}\";"));
    }
    if let Some(n) = p.text_size {
        add(format!("font-size: {n}pt;"));
    }
    r
}

/// The words for a part in messages.
pub fn name(kind: PartKind) -> &'static str {
    kind.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(kind: PartKind) -> PartLook {
        PartLook { part: kind, ..PartLook::default() }
    }

    #[test]
    fn only_what_was_chosen_is_changed() {
        assert_eq!(css(&Parts::default()), "");
        assert_eq!(css(&Parts { parts: vec![part(PartKind::Button)] }), "");
        let p = PartLook { corners: Some(99), color: Some("#FF0066".into()), ..part(PartKind::Button) };
        let c = css(&Parts { parts: vec![p] });
        assert!(c.contains("border-radius: 99px;") && c.contains("background-color: #FF0066;") && !c.contains("font"), "{c}");
        assert!(c.contains("color: #"), "the text on a new colour stays readable: {c}");
    }

    #[test]
    fn nothing_in_a_file_can_break_the_style_sheet() {
        let p = PartLook { font: Some("A\"; } * { color: red; \n".into()), color: Some("red; }".into()), ..part(PartKind::Field) };
        let c = css(&Parts { parts: vec![p] });
        assert_eq!((c.matches('{').count(), c.matches('}').count(), c.matches('"').count()), (1, 1, 2), "{c}");
    }
}
