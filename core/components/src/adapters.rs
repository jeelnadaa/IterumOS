// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings of programs that aren't ours, in our words (SPEC section 6.3). `iterum_system::adapters` writes
//! them where each program looks for them.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirefoxTabs {
    /// Above the address.
    Top,
    /// In a column on the left. There is room for longer names.
    Left,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowBar {
    /// Always.
    Always,
    /// Only on a new, empty tab.
    NewTab,
    /// Never.
    Never,
}

/// Firefox: its tabs, bars and first page. Changes count from its next start. Tested with Firefox 162.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs", file = "adapters", title = "Firefox")]
pub struct Firefox {
    /// Lets IterumOS set up Firefox. Switched off again, Firefox has the settings from before.
    #[setting(default = false)]
    pub enabled: bool,
    /// Where the tabs are.
    #[setting(default = FirefoxTabs::Top)]
    pub tabs: FirefoxTabs,
    /// Makes tabs and bars thinner, so that more of the page fits.
    #[setting(default = false)]
    pub compact: bool,
    /// The colours of the design, and glass behind the bars.
    #[setting(default = true, title = "Design")]
    pub design: bool,
    /// The bar with your bookmarks.
    #[setting(default = ShowBar::NewTab, title = "Bookmarks bar")]
    pub bookmarks: ShowBar,
    /// The page it starts with, such as https://example.org. Empty for its own.
    #[setting(default = "", title = "First page")]
    pub home: String,
    /// Opens the pages that were open before.
    #[setting(default = false, title = "Go on where you stopped")]
    pub restore: bool,
    /// Leaves out advertising and suggestions on the first page.
    #[setting(default = true, title = "No advertising")]
    pub quiet: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeMenu {
    /// A row with all menus.
    Shown,
    /// One button with all menus.
    Button,
    /// Hidden. Alt shows it.
    Hidden,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeBar {
    /// On the side.
    Side,
    /// Above the list of files.
    Top,
    /// Hidden.
    Hidden,
}

/// Visual Studio Code, Code - OSS and VSCodium. Open windows change at once. Tested with version 1.138.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs", file = "adapters", name = "vscode", title = "VS Code")]
pub struct VsCode {
    /// Lets IterumOS set it up. Switched off again, it has the settings from before.
    #[setting(default = false)]
    pub enabled: bool,
    /// The accent, light or dark, and the font of the design.
    #[setting(default = true, title = "Design")]
    pub design: bool,
    /// Size of the text.
    #[setting(default = 14u32, range = 8..=32, unit = "px")]
    pub font_size: u32,
    /// The menus.
    #[setting(default = CodeMenu::Button)]
    pub menu: CodeMenu,
    /// The icons that change what the side shows.
    #[setting(default = CodeBar::Side, title = "Side icons")]
    pub icons: CodeBar,
    /// A small picture of the whole file on the right.
    #[setting(default = true, title = "Overview of the file")]
    pub minimap: bool,
    /// Saves by itself, a moment after the last change.
    #[setting(default = false, title = "Save by itself")]
    pub auto_save: bool,
}
