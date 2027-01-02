// SPDX-License-Identifier: GPL-3.0-or-later
//! Colours, fonts, wallpaper, animation.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Light windows and panels.
    Light,
    /// Dark windows and panels.
    Dark,
    /// Light by day, dark in the evening.
    Auto,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// Clear, with light on its edges. Shows softly what is behind.
    Glass,
    /// One flat colour, taken from the wallpaper.
    Flat,
    /// Plain grey, light or dark.
    Plain,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effects {
    /// Everything the graphics chip can do easily.
    Auto,
    /// Glass always shows what lies behind it, windows too.
    Full,
    /// Glass shows only the wallpaper. For weak PCs and longer battery.
    Light,
}

/// The overall look: which desktop you start from, colours and text.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look")]
pub struct Theme {
    /// The layout and shortcuts everything starts from.
    #[setting(default = "windows", title = "Desktop style", suggest = "iterum|windows|mac|tiling")]
    pub base: String,
    /// The shortcuts you know, if they aren't those of the desktop style. Empty uses the ones that belong to it.
    #[setting(default = "", suggest = "iterum|windows|mac|tiling")]
    pub shortcuts: String,
    /// An extra look on top of the desktop style. "light-pc" is for older PCs. Empty for none.
    #[setting(default = "", suggest = "light-pc", advanced)]
    pub look: String,
    /// Light or dark.
    #[setting(default = Scheme::Dark, title = "Colours")]
    pub scheme: Scheme,
    /// The colour for buttons, selections and the current item. "wallpaper" takes it from the picture.
    #[setting(default = "wallpaper", kind = "Color", suggest = "wallpaper", title = "Accent colour")]
    pub accent: String,
    /// What panels and windows are made of.
    #[setting(default = Material::Glass)]
    pub material: Material,
    /// How much work the look may make.
    #[setting(default = Effects::Auto)]
    pub effects: Effects,
    /// The font for menus and windows.
    #[setting(default = "Inter", kind = "Font")]
    pub font: String,
    /// The font for headings and large numbers. Empty uses the one for text.
    #[setting(default = "", kind = "Font", title = "Font for headings")]
    pub heading_font: String,
    /// The font for code and the terminal.
    #[setting(default = "JetBrains Mono", kind = "Font", title = "Code font")]
    pub code_font: String,
    /// Size of normal text.
    #[setting(default = 11u32, range = 6..=32, unit = "pt", title = "Text size")]
    pub font_size: u32,
    /// Icon set. "Iterum" is ours; in the flat material it takes the colours of the wallpaper.
    #[setting(default = "Iterum", title = "Icons", suggest = "Iterum|Papirus|Adwaita")]
    pub icons: String,
    /// How round the corners of buttons and panels are.
    #[setting(default = 8u32, range = 0..=32, unit = "px", title = "Panel corners")]
    pub corners: u32,
    /// Lets what is behind panels shine through.
    #[setting(default = 0.85, range = 0.0..=1.0, step = 0.05, title = "Panel opacity")]
    pub opacity: f64,
    /// Stronger contrast between text and background.
    #[setting(default = false)]
    pub high_contrast: bool,
    /// Turns off movement that isn't needed.
    #[setting(default = false)]
    pub reduce_motion: bool,
    /// Gives programs from elsewhere this look too: glass, colours, corners, icons and fonts, as far as they allow it.
    #[setting(default = true, title = "Other programs too")]
    pub other_programs: bool,
    /// Uses what you wrote in style.css. Super+Ctrl+Shift+Esc turns it off when nothing can be used any more.
    #[setting(default = true, title = "Your own CSS")]
    pub css: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Covers the screen. Edges may be cut off.
    Fill,
    /// Shows the whole picture. Bars may appear.
    Fit,
    /// Stretches the picture to the screen.
    Stretch,
    /// Original size in the middle.
    Center,
    /// Repeats a small picture.
    Tile,
}

/// A frame around the desktop. The bar and the panels are part of it.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look", title = "Desktop frame")]
pub struct DesktopFrame {
    /// Draws the frame.
    #[setting(default = false)]
    pub enabled: bool,
    /// How wide it is where there is no bar.
    #[setting(default = 10u32, range = 0..=100, unit = "px")]
    pub size: u32,
    /// How round the corners of the picture inside are.
    #[setting(default = 20u32, range = 0..=100, unit = "px")]
    pub radius: u32,
    /// Its colour. "wallpaper" takes it from the picture.
    #[setting(default = "wallpaper", kind = "Color", suggest = "wallpaper")]
    pub color: String,
}

/// The picture or colour behind your windows.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look")]
pub struct Wallpaper {
    /// A picture file, or the name of one that comes with the system. Those have a light and a dark version. Empty shows only the colour.
    #[setting(default = "silk", kind = "Path", suggest = "silk|snow|moonrise|apricot|dune|evening|cello|piano|horn")]
    pub picture: String,
    /// How the picture fits the screen.
    #[setting(default = Fit::Fill)]
    pub fit: Fit,
    /// The colour behind the picture.
    #[setting(default = "#15171C", kind = "Color")]
    pub color: String,
}

/// What you see while the PC starts.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look", file = "boot")]
pub struct BootAnimation {
    /// Which animation. "still" shows the logo without moving.
    #[setting(default = "iterum", suggest = "iterum|still")]
    pub style: String,
    /// Colour behind everything.
    #[setting(default = "#15171C", kind = "Color")]
    pub background: String,
    /// Colour of the logo and text.
    #[setting(default = "#F4F6F9", kind = "Color")]
    pub foreground: String,
    /// Colour of the square in the logo.
    #[setting(default = "#F2B01E", kind = "Color")]
    pub accent: String,
    /// Your own picture instead of the name. "default" keeps the IterumOS name.
    #[setting(default = "default", kind = "Path")]
    pub logo: String,
    /// How fast it moves. 1 is normal.
    #[setting(default = 1.0, range = 0.25..=4.0, step = 0.25)]
    pub speed: f64,
    /// Turn off to show the logo without moving.
    #[setting(default = true)]
    pub motion: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Moment {
    /// A window opens.
    WindowOpen,
    /// A window closes.
    WindowClose,
    /// A window changes place or size.
    WindowMove,
    /// A window is minimized or brought back.
    WindowMinimize,
    /// Windows fade when the focus changes.
    Fade,
    /// The border changes colour.
    Border,
    /// The desktop changes.
    Desktop,
    /// A hidden desktop slides in.
    HiddenDesktop,
    /// The overview opens or closes.
    Overview,
    /// A button of the mouse is pressed.
    Press,
    /// A menu or panel opens or closes.
    Panel,
    /// The design, the colours or the wallpaper change.
    Look,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationStyle {
    /// The usual style for this moment.
    Default,
    /// Only gets more or less visible.
    Fade,
    /// Slides in from the nearest side.
    Slide,
    /// Slides from left or right.
    SlideHorizontal,
    /// Slides from top or bottom.
    SlideVertical,
    /// Grows from a slightly smaller size.
    Grow,
    /// Shrinks into its button on the taskbar or Dock. For minimizing.
    ToIcon,
    /// Is drawn into its button like smoke into a bottle. For minimizing.
    Genie,
    /// Slides all the way out from behind the edge or the bar.
    Drawer,
    /// Is pulled open from the left. For opening and closing windows.
    Unfold,
    /// Slanted panes open side by side. For a new look.
    Panes,
    /// A drop falls where the pointer is and spreads. For a new look.
    Drop,
    /// The repeat sign crosses the screen. For a new look.
    Repeat,
    /// No movement.
    None,
}

/// One kind of movement.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Animation {
    /// When it plays.
    #[setting(positional, identity, default = Moment::WindowOpen)]
    pub moment: Moment,
    /// How it moves.
    #[setting(default = AnimationStyle::Default)]
    pub style: AnimationStyle,
    /// How long it takes.
    #[setting(default = 200u32, range = 0..=3000, unit = "ms")]
    pub duration: u32,
    /// How the speed changes: a built-in name or one of your own curves.
    #[setting(default = "smooth", suggest = "smooth|linear|ease|snappy|bounce|spring")]
    pub curve: String,
    /// For "grow": the size it starts from.
    #[setting(default = 0.92, range = 0.0..=1.0)]
    pub from: f64,
}

/// A curve of your own, as in CSS `cubic-bezier`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Curve {
    /// The name to use in an animation.
    #[setting(positional, identity)]
    pub name: String,
    /// First point, across.
    #[setting(default = 0.25, range = 0.0..=1.0)]
    pub x1: f64,
    /// First point, up. Outside 0 to 1 overshoots.
    #[setting(default = 0.1, range = -3.0..=4.0)]
    pub y1: f64,
    /// Second point, across.
    #[setting(default = 0.25, range = 0.0..=1.0)]
    pub x2: f64,
    /// Second point, up.
    #[setting(default = 1.0, range = -3.0..=4.0)]
    pub y2: f64,
}

/// A springy movement of your own.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Spring {
    /// The name to use in an animation.
    #[setting(positional, identity)]
    pub name: String,
    /// How strongly it pulls to the end.
    #[setting(default = 300.0, range = 1.0..=2000.0, step = 10.0)]
    pub stiffness: f64,
    /// 1 stops without swinging. Less swings more.
    #[setting(default = 0.8, range = 0.1..=2.0)]
    pub damping: f64,
    /// How heavy it feels.
    #[setting(default = 1.0, range = 0.1..=10.0, step = 0.1)]
    pub mass: f64,
}

/// How windows, desktops and panels move.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look")]
pub struct Animations {
    /// Turns all movement on or off.
    #[setting(default = true)]
    pub enabled: bool,
    /// Speed of everything. 2 is twice as fast.
    #[setting(default = 1.0, range = 0.1..=10.0, step = 0.1)]
    pub speed: f64,
    /// Windows sway softly when you drag them.
    #[setting(default = false)]
    pub wobble: bool,
    /// How far they stay behind your hand.
    #[setting(default = 1.0, range = 0.1..=2.0, step = 0.1, advanced)]
    pub wobble_strength: f64,
    /// How firm they are. Less is softer and slower.
    #[setting(default = 1.0, range = 0.2..=5.0, step = 0.1, advanced)]
    pub wobble_stiffness: f64,
    /// How soon they rest. 1 stops without swinging back and forth.
    #[setting(default = 0.35, range = 0.05..=1.0, step = 0.05, advanced)]
    pub wobble_damping: f64,
    /// Settings for one kind of movement.
    #[setting(node = "animation", records, merge, advanced)]
    pub animations: Vec<Animation>,
    /// Your own curves.
    #[setting(node = "curve", records, merge, advanced)]
    pub curves: Vec<Curve>,
    /// Your own springs.
    #[setting(node = "spring", records, merge, advanced)]
    pub springs: Vec<Spring>,
}
