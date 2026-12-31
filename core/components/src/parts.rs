// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes to one kind of part only, such as buttons or lists (SPEC section 6.2).

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// Buttons.
    Button,
    /// Boxes to type in, for text and for numbers.
    Field,
    /// Switches. The colour is the one when it is on.
    Switch,
    /// Ticks and circles to choose with.
    Check,
    /// The knob of sliders.
    Slider,
    /// Bars that show how far something is.
    Progress,
    /// Rows of lists and side bars. The colour is that of the chosen row.
    List,
    /// Menus and what opens over a window.
    Menu,
    /// Tabs, and groups of buttons of which one is chosen. The colour is that of the chosen one.
    Tab,
    /// Boxes that hold things that belong together.
    Card,
    /// Small help texts under the pointer.
    Tooltip,
    /// Bars for scrolling.
    ScrollBar,
    /// The row at the top of a window.
    TitleRow,
    /// Titles and headings.
    Heading,
}

/// How one kind of part looks. What isn't said comes from the theme.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct PartLook {
    /// Which part.
    #[setting(positional, identity, default = PartKind::Button)]
    pub part: PartKind,
    /// Its colour.
    #[setting(kind = "Color")]
    pub color: Option<String>,
    /// The colour of the text in it.
    #[setting(kind = "Color")]
    pub text: Option<String>,
    /// How round its corners are.
    #[setting(range = 0..=99, unit = "px")]
    pub corners: Option<u32>,
    /// Space between its edge and what is in it.
    #[setting(range = 0..=48, unit = "px")]
    pub space: Option<u32>,
    /// Thickness of a line around it.
    #[setting(range = 0..=12, unit = "px")]
    pub border: Option<u32>,
    /// Colour of that line.
    #[setting(kind = "Color")]
    pub border_color: Option<String>,
    /// Font of the text in it.
    #[setting(kind = "Font")]
    pub font: Option<String>,
    /// Size of the text in it.
    #[setting(range = 6..=72, unit = "pt")]
    pub text_size: Option<u32>,
}

/// Single parts that look different from the theme, in all programs or in one.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look", title = "Single parts")]
pub struct Parts {
    /// One kind of part and how it looks.
    #[setting(node = "part", records, merge)]
    pub parts: Vec<PartLook>,
}

impl Parts {
    pub fn of(&self, kind: PartKind) -> Option<&PartLook> {
        self.parts.iter().find(|p| p.part == kind)
    }
}
