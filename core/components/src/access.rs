// SPDX-License-Identifier: GPL-3.0-or-later
//! Help for people who don't see the screen.

use iterum_schema::Component;

/// Reads aloud what is on the screen. It is Orca, the one most people on Linux use.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "PC", title = "Screen reader")]
pub struct ScreenReader {
    /// Reads aloud where you are, what you type and what changes.
    #[setting(default = false)]
    pub enabled: bool,
}
