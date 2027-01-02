// SPDX-License-Identifier: GPL-3.0-or-later
//! The programs that come with IterumOS.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesView {
    /// Names with size, type and date.
    Details,
    /// Large icons.
    Icons,
    /// One column per folder, as on a Mac.
    Columns,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    /// Name.
    Name,
    /// Newest first.
    Date,
    /// Largest first.
    Size,
    /// Type.
    Type,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clicks {
    /// One click opens.
    One,
    /// Two clicks open.
    Two,
}

/// The file manager.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs", file = "files", title = "Files")]
pub struct FileManager {
    /// How folders are shown.
    #[setting(default = FilesView::Icons)]
    pub view: FilesView,
    /// Order of files.
    #[setting(default = SortBy::Name)]
    pub sort: SortBy,
    /// Puts folders before files.
    #[setting(default = true)]
    pub folders_first: bool,
    /// Shows hidden files.
    #[setting(default = false)]
    pub hidden: bool,
    /// Shows the end of the name, such as .txt.
    #[setting(default = true)]
    pub extensions: bool,
    /// Size of icons in the icon view.
    #[setting(default = 82u32, range = 24..=256, unit = "px")]
    pub icon_size: u32,
    /// Shows the preview panel.
    #[setting(default = true)]
    pub preview: bool,
    /// Width of the preview panel.
    #[setting(default = 206u32, range = 160..=800, unit = "px")]
    pub preview_width: u32,
    /// Shows the places on the left.
    #[setting(default = true)]
    pub sidebar: bool,
    /// How many clicks open a file.
    #[setting(default = Clicks::Two)]
    pub open_with: Clicks,
    /// Asks before moving files to the trash.
    #[setting(default = false)]
    pub confirm_trash: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    /// A filled block.
    Block,
    /// A thin line.
    Bar,
    /// A line under the letter.
    Underline,
}

/// The terminal.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs")]
pub struct Terminal {
    /// Text size.
    #[setting(default = 10u32, range = 6..=48, unit = "pt")]
    pub font_size: u32,
    /// Font. Empty uses the code font from the theme.
    #[setting(default = "", kind = "Font")]
    pub font: String,
    /// Shape of the cursor.
    #[setting(default = CursorShape::Block)]
    pub cursor: CursorShape,
    /// Makes the cursor blink.
    #[setting(default = true)]
    pub blink: bool,
    /// Lines that can be scrolled back. More uses more memory.
    #[setting(default = 10000u32, range = 0..=1000000, step = 1000)]
    pub scrollback: u32,
    /// How solid the window is.
    #[setting(default = 1.0, range = 0.1..=1.0)]
    pub opacity: f64,
    /// Space around the text.
    #[setting(default = 16u32, range = 0..=64, unit = "px")]
    pub padding: u32,
    /// Background colour. Empty follows the theme.
    #[setting(default = "")]
    pub background: String,
    /// Text colour. Empty follows the theme.
    #[setting(default = "")]
    pub foreground: String,
    /// The program that runs inside. Empty uses your normal shell.
    #[setting(default = "", kind = "Command")]
    pub shell: String,
    /// Copies text as soon as it is selected.
    #[setting(default = false)]
    pub copy_on_select: bool,
    /// Asks before closing while a program is running.
    #[setting(default = true)]
    pub confirm_close: bool,
}

/// The window where everything is set.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs", name = "settings-window", title = "Settings")]
pub struct SettingsWindow {
    /// Shows every setting at once. Without it, what few people need is folded away under "Advanced".
    #[setting(default = false)]
    pub everything: bool,
}

/// Running programs and what they use.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs")]
pub struct TaskManager {
    /// How often numbers are updated.
    #[setting(default = 1000u32, range = 250..=10000, step = 250, unit = "ms")]
    pub interval: u32,
    /// Also shows programs of the system.
    #[setting(default = false)]
    pub all_processes: bool,
    /// Asks before ending a program.
    #[setting(default = true)]
    pub confirm_end: bool,
}

/// Pictures of the screen.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs")]
pub struct Screenshots {
    /// Where they are saved.
    #[setting(default = "~/Pictures/Screenshots", kind = "Path")]
    pub folder: String,
    /// Name of the file, using the time.
    #[setting(default = "Screenshot %Y-%m-%d %H%M%S", advanced)]
    pub name: String,
    /// Saves a file.
    #[setting(default = true)]
    pub save: bool,
    /// Copies the picture, ready to paste.
    #[setting(default = true)]
    pub copy: bool,
    /// Includes the pointer.
    #[setting(default = false)]
    pub pointer: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HowOften {
    /// Only when you start it.
    Never,
    /// Each day.
    Daily,
    /// Each week.
    Weekly,
}

/// Copies of your files on another drive.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "Backup")]
pub struct Backup {
    /// How often it runs by itself, whenever the drive is connected.
    #[setting(default = HowOften::Daily, title = "By itself")]
    pub every: HowOften,
    /// What is kept. Folders are in your home folder, unless they begin with a stroke.
    #[setting(node = "folder", default = folders())]
    pub folders: Vec<String>,
    /// What isn't kept, such as *.iso. Caches and the trash never are.
    #[setting(node = "leave-out", advanced, title = "Leave out")]
    pub leave_out: Vec<String>,
    /// Where it goes: a folder on another drive, or an address for restic such as sftp:me@server:/backup.
    #[setting(default = "", advanced, title = "Place")]
    pub to: String,
}

fn folders() -> Vec<String> {
    ["Desktop", "Documents", "Pictures", "Music", "Videos", ".config"].map(Into::into).into()
}
