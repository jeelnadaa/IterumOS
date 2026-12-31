// SPDX-License-Identifier: GPL-3.0-or-later
//! The top row of a program.
//!
//! Some designs have no title bar above it (`title-bar { merged #true }`). The buttons of the window
//! then lie on this row, so it leaves room for them, and it moves the window when it is dragged.

use gtk::prelude::*;
use iterum_components::{ButtonStyle, Side, TitleBar};

/// Puts something in the top row.
pub fn row(child: &impl IsA<gtk::Widget>) -> gtk::WindowHandle {
    let h = gtk::WindowHandle::builder().child(child).build();
    h.add_css_class("head");
    h
}

/// The top of a bar at the side, where a Mac has the buttons. Takes no room in other designs.
pub fn side_top() -> gtk::WindowHandle {
    let h = gtk::WindowHandle::new();
    h.add_css_class("side-top");
    h
}

/// The title of a page, for the top row.
pub fn title(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
    l.add_css_class("title");
    l.set_accessible_role(gtk::AccessibleRole::Heading);
    l
}

/// The size to open a window with, so that it is this large with its title bar.
pub fn size(set: &TitleBar, width: i32, height: i32) -> (i32, i32) {
    (width, if set.enabled && !set.merged { height - set.height as i32 } else { height })
}

/// How much room the buttons need. The compositor draws them, in `title_buttons`.
fn room(set: &TitleBar) -> u32 {
    let n = set.buttons.len() as u32;
    match set.button_style {
        ButtonStyle::Flat => 46 * n,
        ButtonStyle::Circles => 23 * n + 27,
        ButtonStyle::Shapes => 32 * n + 20,
    }
}

/// The part of the style sheet that depends on where the buttons are.
pub fn css(set: &TitleBar) -> String {
    if !set.merged || !set.enabled {
        return String::new();
    }
    let (room, height) = (room(set), set.merged_height());
    match set.buttons_side {
        Side::Right => format!(
            ".head {{ padding-right: {room}px; min-height: {height}px; }}\n\
             notebook.top-row > header {{ padding-right: {room}px; min-height: {height}px; }}\n"
        ),
        Side::Left => format!(
            ".side-top {{ min-height: {}px; }}\n.head {{ min-height: {height}px; }}\n.head.first {{ padding-left: {room}px; }}\n\
             notebook.top-row > header {{ padding-left: {room}px; min-height: {height}px; }}\n\
             .narrow .side {{ margin: 4px 0 4px 4px; min-width: {room}px; }}\n\
             .side {{ margin: 8px 0 8px 8px; border-radius: 14px; border-right: none; background: alpha(@it_text, 0.07); box-shadow: inset 0 0 0 1px alpha(@it_text, 0.1); }}\n",
            height.saturating_sub(4)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_is_only_left_where_buttons_are() {
        let set = TitleBar::default();
        assert_eq!(css(&set), "", "with a title bar of its own");
        let right = TitleBar { merged: true, button_style: ButtonStyle::Shapes, ..set.clone() };
        assert!(css(&right).contains("padding-right: 116px"), "{}", css(&right));
        let left = TitleBar { buttons_side: Side::Left, button_style: ButtonStyle::Circles, ..right.clone() };
        assert!(css(&left).contains("padding-left: 96px") && !css(&left).contains("padding-right"), "{}", css(&left));
        assert_eq!(css(&TitleBar { enabled: false, ..right }), "", "without any buttons");
    }
}
