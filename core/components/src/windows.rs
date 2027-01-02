// SPDX-License-Identifier: GPL-3.0-or-later
//! How windows look and how they are arranged.

use iterum_schema::{Choice, Component, Gradient};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusMouse {
    /// A window gets the focus when you click it.
    Click,
    /// A window gets the focus when the pointer enters it.
    Hover,
}

/// Borders, corners, gaps, shadow and see-through windows.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows")]
pub struct Windows {
    /// How round window corners are.
    #[setting(default = 8u32, range = 0..=64, unit = "px")]
    pub corner_radius: u32,
    /// The shape of the corners. 2 is a part of a circle, 4 flows into the sides as on a phone.
    #[setting(default = 2.0, range = 1.0..=10.0, step = 0.5, advanced)]
    pub corner_shape: f64,
    /// Thickness of the border.
    #[setting(default = 1u32, range = 0..=20, unit = "px")]
    pub border_width: u32,
    /// Border of the current window. Several colours make a gradient. "accent" is the accent colour.
    #[setting(default = "#4A5158", title = "Border, current window")]
    pub border_active: Gradient,
    /// Border of the other windows.
    #[setting(default = "#30353A", title = "Border, other windows")]
    pub border_inactive: Gradient,
    /// Space between tiled windows.
    #[setting(default = 6u32, range = 0..=100, unit = "px", title = "Gap between windows")]
    pub gap_inner: u32,
    /// Space between tiled windows and the edge of the screen.
    #[setting(default = 6u32, range = 0..=200, unit = "px", title = "Gap around windows")]
    pub gap_outer: u32,
    /// Leaves out gaps, border and round corners when there is only one tiled window.
    #[setting(default = false, advanced)]
    pub smart_gaps: bool,
    /// How solid the current window is.
    #[setting(default = 1.0, range = 0.1..=1.0, title = "Opacity, current window")]
    pub opacity_active: f64,
    /// How solid other windows are.
    #[setting(default = 1.0, range = 0.1..=1.0, title = "Opacity, other windows")]
    pub opacity_inactive: f64,
    /// How solid fullscreen windows are.
    #[setting(default = 1.0, range = 0.1..=1.0, advanced, title = "Opacity, fullscreen")]
    pub opacity_fullscreen: f64,
    /// Darkens windows that aren't in use.
    #[setting(default = 0.0, range = 0.0..=1.0)]
    pub dim_inactive: f64,
    /// Darkens the window behind a question or dialog.
    #[setting(default = 0.0, range = 0.0..=1.0, advanced)]
    pub dim_behind_dialog: f64,
    /// Draws a shadow around windows.
    #[setting(default = true)]
    pub shadow: bool,
    /// How far the shadow reaches.
    #[setting(default = 24u32, range = 0..=100, unit = "px", advanced)]
    pub shadow_size: u32,
    /// Colour and strength of the shadow. The last two digits are the strength.
    #[setting(default = "#00000066", kind = "Color", advanced, title = "Shadow colour")]
    pub shadow_color: String,
    /// Shadow of windows that aren't in use.
    #[setting(default = "#00000033", kind = "Color", advanced, title = "Shadow colour, other windows")]
    pub shadow_color_inactive: String,
    /// Moves the shadow sideways.
    #[setting(default = 0, range = -100..=100, unit = "px", advanced, title = "Shadow sideways")]
    pub shadow_x: i32,
    /// Moves the shadow down.
    #[setting(default = 6, range = -100..=100, unit = "px", advanced, title = "Shadow down")]
    pub shadow_y: i32,
    /// How large the shadow is compared to the window. Below 1 it only looks out at the side it is moved to.
    #[setting(default = 1.0, range = 0.0..=1.5, step = 0.05, advanced, title = "Shadow scale")]
    pub shadow_scale: f64,
    /// How quickly the shadow fades. 1 is as usual, more keeps it close to the window.
    #[setting(default = 1.0, range = 0.3..=5.0, step = 0.1, advanced, title = "Shadow falloff")]
    pub shadow_falloff: f64,
    /// A shadow with a hard edge, as in a drawing.
    #[setting(default = false, advanced, title = "Hard shadow")]
    pub shadow_hard: bool,
    /// Lights up the edge of the current window.
    #[setting(default = false, advanced)]
    pub glow: bool,
    /// Colour of that light.
    #[setting(default = "#F2B01E66", kind = "Color", advanced, title = "Glow colour")]
    pub glow_color: String,
    /// The light around the other windows. Nothing, unless a colour is chosen.
    #[setting(default = "#00000000", kind = "Color", advanced, title = "Glow colour, other windows")]
    pub glow_color_inactive: String,
    /// Blurs what is behind see-through windows and panels.
    #[setting(default = true)]
    pub blur: bool,
    /// How strong the blur is. More passes cost more power.
    #[setting(default = 3u32, range = 1..=8, advanced)]
    pub blur_passes: u32,
    /// How wide the blur spreads.
    #[setting(default = 4.0, range = 0.5..=20.0, step = 0.5, advanced)]
    pub blur_size: f64,
    /// Fine grain that hides colour steps in the blur.
    #[setting(default = 0.02, range = 0.0..=0.5, step = 0.01, advanced)]
    pub blur_noise: f64,
    /// Colour strength of the blur.
    #[setting(default = 1.9, range = 0.0..=3.0, advanced)]
    pub blur_saturation: f64,
    /// Whether windows need a click to get the focus.
    #[setting(default = FocusMouse::Click, title = "Focus follows")]
    pub focus: FocusMouse,
    /// How far the pointer has to move before the focus goes along. Keeps it where it is when the mouse only trembles.
    #[setting(default = 0u32, range = 0..=200, unit = "px", advanced)]
    pub focus_distance: u32,
    /// A click that brings a window to the front also counts inside it. Otherwise it only brings it to the front.
    #[setting(default = true, advanced)]
    pub click_counts: bool,
    /// Brings a window to the front when it gets the focus.
    #[setting(default = true, advanced)]
    pub raise_on_focus: bool,
    /// Lets a program take the focus by itself. Otherwise its button lights up.
    #[setting(default = false, advanced)]
    pub allow_focus_stealing: bool,
    /// Resizes by dragging the border.
    #[setting(default = true, advanced)]
    pub resize_on_border: bool,
    /// How close to the border counts.
    #[setting(default = 8u32, range = 1..=50, unit = "px", advanced)]
    pub resize_area: u32,
    /// Hides a terminal while a program started from it is open.
    #[setting(default = false, advanced)]
    pub swallow_terminals: bool,
}

/// How glass is drawn. Each option can be different for one program.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows")]
pub struct Glass {
    /// How much the edge of a pane bends what is behind it, like a thick piece of glass.
    #[setting(default = 0.0, range = 0.0..=1.0, step = 0.05)]
    pub refraction: f64,
    /// Parts the colours where the glass bends, as a prism does.
    #[setting(default = 0.0, range = 0.0..=1.0, step = 0.05)]
    pub fringes: f64,
    /// Light on the edge of a pane, from above.
    #[setting(default = 0.0, range = 0.0..=1.0, step = 0.05)]
    pub edge_light: f64,
    /// A colour in the glass. The last two digits say how much of it.
    #[setting(default = "#00000000", kind = "Color")]
    pub tint: String,
    /// How bright what shines through is. 1 is as it is.
    #[setting(default = 1.0, range = 0.2..=2.0, step = 0.05)]
    pub brightness: f64,
    /// Difference between light and dark behind the glass. 1 is as it is.
    #[setting(default = 1.0, range = 0.0..=2.0, step = 0.05)]
    pub contrast: f64,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// On the right, as in Windows.
    Right,
    /// On the left, as on a Mac.
    Left,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonStyle {
    /// Wide buttons with thin symbols.
    Flat,
    /// Small coloured circles.
    Circles,
    /// The shapes of the logo: a thin bar, a square and a circle.
    Shapes,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowButton {
    /// Hides the window.
    Minimize,
    /// Fills the screen.
    Maximize,
    /// Closes the window.
    Close,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleClick {
    /// Makes the window fill the screen.
    Maximize,
    /// Hides the window.
    Minimize,
    /// Nothing.
    None,
}

/// The bar at the top of a window with its title and buttons.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows")]
pub struct TitleBar {
    /// Shows title bars. Turn off for a tiling desktop.
    #[setting(default = true)]
    pub enabled: bool,
    /// How high it is.
    #[setting(default = 32u32, range = 16..=64, unit = "px")]
    pub height: u32,
    /// Leaves out the bar on the programs that come with the system. Their own top row takes its place, with the buttons on it.
    #[setting(default = false, title = "One row with the program")]
    pub merged: bool,
    /// Which side the buttons are on.
    #[setting(default = Side::Right)]
    pub buttons_side: Side,
    /// How the buttons look.
    #[setting(default = ButtonStyle::Flat)]
    pub button_style: ButtonStyle,
    /// Puts the title in the middle.
    #[setting(default = false)]
    pub center_title: bool,
    /// Shows the program's icon.
    #[setting(default = true)]
    pub icon: bool,
    /// Its colour in the window in use. Empty takes it from the theme.
    #[setting(kind = "Color", advanced, title = "Colour")]
    pub background: Option<String>,
    /// Its colour in the other windows.
    #[setting(kind = "Color", advanced, title = "Colour, other windows")]
    pub background_inactive: Option<String>,
    /// The colour of the title in the window in use. Empty takes it from the theme.
    #[setting(kind = "Color", advanced, title = "Text colour")]
    pub text: Option<String>,
    /// The colour of the title in the other windows.
    #[setting(kind = "Color", advanced, title = "Text colour, other windows")]
    pub text_inactive: Option<String>,
    /// What a double click does.
    #[setting(default = TitleClick::Maximize)]
    pub double_click: TitleClick,
    /// The buttons, in order.
    #[setting(node = "button", default = vec![WindowButton::Minimize, WindowButton::Maximize, WindowButton::Close])]
    pub buttons: Vec<WindowButton>,
}

/// Snapping windows to edges and corners.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows")]
pub struct Snapping {
    /// Snaps a window when you drag it to an edge.
    #[setting(default = true, title = "Snap to the edges")]
    pub enabled: bool,
    /// How close to the edge the pointer must be.
    #[setting(default = 12u32, range = 1..=100, unit = "px")]
    pub distance: u32,
    /// Fills the screen when you drag to the top.
    #[setting(default = true)]
    pub top_maximizes: bool,
    /// Offers your other windows for the empty half.
    #[setting(default = true)]
    pub suggest: bool,
    /// Space around snapped windows.
    #[setting(default = 0u32, range = 0..=50, unit = "px", title = "Gap between snapped windows")]
    pub gap: u32,
    /// Makes floating windows stick to other windows while you move them.
    #[setting(default = false, advanced)]
    pub to_windows: bool,
}

/// Several desktops for different work.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows")]
pub struct Desktops {
    /// How many desktops there are at the start.
    #[setting(default = 1u32, range = 1..=20)]
    pub count: u32,
    /// Going past the last desktop goes to the first.
    #[setting(default = false)]
    pub wrap: bool,
    /// Makes a new desktop when a window moves past the last one, and removes empty ones.
    #[setting(default = false)]
    pub automatic: bool,
    /// Going to the desktop you are on goes back to the one before.
    #[setting(default = false, advanced)]
    pub back_and_forth: bool,
    /// Going on from the last desktop to the first slides on in the same direction, and not back over all of them.
    #[setting(default = false, advanced)]
    pub go_around: bool,
    /// Space between two desktops while one slides to the other.
    #[setting(default = 0u32, range = 0..=500, unit = "px", advanced)]
    pub gap: u32,
    /// A hidden desktop goes away when you go to another desktop.
    #[setting(default = false, advanced)]
    pub close_hidden: bool,
    /// Names, in order.
    #[setting(node = "name", advanced)]
    pub names: Vec<String>,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayoutKind {
    /// Windows go where you put them.
    Floating,
    /// Each new window splits the space of the current one.
    Dwindle,
    /// One large main window, the others beside it.
    Master,
    /// Columns on an endless strip.
    Scrolling,
    /// One window at a time, filling the desktop.
    Single,
}

/// Arranging windows automatically.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows", file = "tiling")]
pub struct Tiling {
    /// How new desktops arrange windows.
    #[setting(default = LayoutKind::Floating)]
    pub layout: LayoutKind,
    /// Limits how wide a single window gets on a wide screen, as width divided by height. 0 for no limit.
    #[setting(default = 0.0, range = 0.0..=5.0, advanced)]
    pub single_aspect: f64,
    /// Dialogs and small fixed windows float above the tiles.
    #[setting(default = true, advanced)]
    pub float_dialogs: bool,
    /// How dark the desktop gets behind a hidden desktop.
    #[setting(default = 0.3, range = 0.0..=1.0, advanced)]
    pub hidden_desktop_dim: f64,
    /// Size of a hidden desktop.
    #[setting(default = 0.8, range = 0.2..=1.0, advanced)]
    pub hidden_desktop_size: f64,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitSide {
    /// Where the pointer is.
    Pointer,
    /// Left or above.
    First,
    /// Right or below.
    Second,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareOf {
    /// For the window on the left or above.
    First,
    /// For the window that was there before.
    Current,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitWhich {
    /// The window in use.
    Current,
    /// The window under the pointer.
    Pointer,
}

/// The layout where each window splits the space of the current one.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows", file = "tiling", title = "Dwindle layout")]
pub struct Dwindle {
    /// Where a new window goes.
    #[setting(default = SplitSide::Second)]
    pub new_window: SplitSide,
    /// Share of the first window. 0.5 is even.
    #[setting(default = 0.5, range = 0.1..=0.9)]
    pub split: f64,
    /// Keeps the direction of a split when sizes change.
    #[setting(default = false)]
    pub keep_direction: bool,
    /// Splits side by side only when the space is this many times wider than high.
    #[setting(default = 1.0, range = 0.1..=3.0, advanced)]
    pub width_factor: f64,
    /// Which of the two gets the share above.
    #[setting(default = ShareOf::First, advanced)]
    pub split_for: ShareOf,
    /// Which window makes room for a new one.
    #[setting(default = SplitWhich::Current, advanced, title = "Makes room")]
    pub splits: SplitWhich,
    /// The direction chosen with "next-split" stays until you choose another, and not only for one window.
    #[setting(default = false, advanced)]
    pub keep_next: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainPlace {
    /// On the left.
    Left,
    /// On the right.
    Right,
    /// At the top.
    Top,
    /// At the bottom.
    Bottom,
    /// In the middle, others on both sides.
    Center,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewWindow {
    /// Becomes the main window.
    Main,
    /// Goes to the top of the others.
    First,
    /// Goes to the end.
    Last,
    /// Goes after the current window.
    AfterCurrent,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainSide {
    /// On the left.
    Left,
    /// On the right.
    Right,
    /// At the top.
    Top,
    /// At the bottom.
    Bottom,
}

/// The layout with one large main window.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows", file = "tiling", title = "Main window layout")]
pub struct Master {
    /// Where the main window is.
    #[setting(default = MainPlace::Left)]
    pub main: MainPlace,
    /// How much of the screen it takes.
    #[setting(default = 0.55, range = 0.1..=0.9)]
    pub size: f64,
    /// How many windows are in the main area.
    #[setting(default = 1u32, range = 1..=5)]
    pub count: u32,
    /// Where a new window goes.
    #[setting(default = NewWindow::AfterCurrent)]
    pub new_window: NewWindow,
    /// Keeps the main window's size when it is alone.
    #[setting(default = false, advanced)]
    pub keep_when_alone: bool,
    /// A main window in the middle goes there only with so many others. 1 keeps it in the middle with a single one.
    #[setting(default = 2u32, range = 1..=10, advanced)]
    pub center_from: u32,
    /// Where it is until there are so many.
    #[setting(default = MainSide::Left, advanced)]
    pub center_otherwise: MainSide,
    /// Several main windows stand beside each other, and not on top of each other.
    #[setting(default = false, advanced)]
    pub main_beside: bool,
    /// The main window gets the focus when another one closes. Otherwise it is the window used before.
    #[setting(default = false, advanced)]
    pub focus_main_on_close: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// Only as far as needed.
    Fit,
    /// Always in the middle.
    Center,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strip {
    /// New columns come on the right.
    Right,
    /// New columns come on the left.
    Left,
    /// The strip runs down, with rows and not columns.
    Down,
    /// The strip runs up.
    Up,
}

/// The layout with columns on an endless strip.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows", file = "tiling", title = "Scrolling layout")]
pub struct Scrolling {
    /// Width of a new column, as a share of the screen.
    #[setting(default = 0.5, range = 0.1..=1.0)]
    pub column_width: f64,
    /// How the strip moves to the current column.
    #[setting(default = Follow::Fit)]
    pub follow: Follow,
    /// A single column fills the screen.
    #[setting(default = true)]
    pub fill_single: bool,
    /// Where the strip runs.
    #[setting(default = Strip::Right)]
    pub direction: Strip,
    /// Widths that the action "column-width" goes through with "next" and "previous", as shares of the screen.
    #[setting(default = "0.333 0.5 0.667 1", advanced)]
    pub widths: String,
    /// The strip stays where it is if this much of the column can be seen already. 1 always shows all of it.
    #[setting(default = 1.0, range = 0.1..=1.0, advanced)]
    pub min_visible: f64,
    /// Going on from the last column leads to the first.
    #[setting(default = false)]
    pub wrap_focus: bool,
    /// A column moved on from the end comes to the beginning.
    #[setting(default = false)]
    pub wrap_columns: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPlace {
    /// Beside the current tab.
    AfterCurrent,
    /// After all others.
    Last,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDrop {
    /// Only with the keyboard.
    Never,
    /// Dropped on the tabs of another window.
    OnTabs,
    /// Dropped on the tabs or the title bar of another window.
    OnTitle,
}

/// Windows joined into tabs.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows", file = "tiling")]
pub struct Tabs {
    /// Height of the row of tabs.
    #[setting(default = 24u32, range = 12..=64, unit = "px")]
    pub height: u32,
    /// Shows titles on the tabs.
    #[setting(default = true)]
    pub titles: bool,
    /// Colour of the current tab.
    #[setting(default = "#F2B01E")]
    pub active: Gradient,
    /// Colour of the other tabs.
    #[setting(default = "#30353A")]
    pub inactive: Gradient,
    /// Colour of the current tab when the tabs are locked.
    #[setting(default = "#C27A00", advanced)]
    pub locked: Gradient,
    /// Text on the current tab.
    #[setting(default = "#15171C", kind = "Color", advanced)]
    pub text_active: String,
    /// Text on the other tabs.
    #[setting(default = "#F4F6F9", kind = "Color", advanced)]
    pub text_inactive: String,
    /// Space between two tabs.
    #[setting(default = 0u32, range = 0..=40, unit = "px")]
    pub gap: u32,
    /// Space between the tabs and the window.
    #[setting(default = 0u32, range = 0..=40, unit = "px")]
    pub gap_below: u32,
    /// How round the corners of a tab are.
    #[setting(default = 0u32, range = 0..=32, unit = "px")]
    pub radius: u32,
    /// Shows the current tab by a line of this height, and not by its colour. 0 for the colour.
    #[setting(default = 0u32, range = 0..=12, unit = "px")]
    pub line: u32,
    /// Where a window that joins comes.
    #[setting(default = TabPlace::AfterCurrent, advanced)]
    pub place: TabPlace,
    /// Dragging a window onto another one joins them.
    #[setting(default = TabDrop::OnTabs)]
    pub drop: TabDrop,
    /// A window taken out of the tabs gets the focus. Otherwise the tabs keep it.
    #[setting(default = true, advanced)]
    pub focus_taken_out: bool,
    /// New windows join the tabs of the current window.
    #[setting(default = false)]
    pub join_new: bool,
    /// Closes a tab with a middle click.
    #[setting(default = true, advanced)]
    pub middle_click_close: bool,
}

impl TitleBar {
    /// How high the top row of a program is when the buttons lie on it.
    pub fn merged_height(&self) -> u32 {
        match self.button_style {
            ButtonStyle::Shapes => 56,
            _ => 54,
        }
    }
}
