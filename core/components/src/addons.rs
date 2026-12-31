// SPDX-License-Identifier: GPL-3.0-or-later
//! Which add-ons are switched on, and what they may do.

use iterum_schema::Component;

/// Small extras for the bar that anyone can make. Each can do only what you allowed.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Programs", title = "Add-ons")]
pub struct Addons {
    /// The add-ons that are switched on, in the order they stand on the bar.
    #[setting(node = "use", default = Vec::new(), title = "Switched on")]
    pub used: Vec<String>,
    /// What each may do: its name, a kind and what it is for, such as "weather network api.example.org".
    #[setting(node = "allow", default = Vec::new(), title = "Allowed")]
    pub allowed: Vec<String>,
}

impl Addons {
    pub fn is_on(&self, name: &str) -> bool {
        self.used.iter().any(|u| u == name)
    }

    pub fn line(name: &str, (kind, what): (&str, &str)) -> String {
        format!("{name} {kind} {what}").trim_end().to_string()
    }

    pub fn allows(&self, name: &str, right: (&str, &str)) -> bool {
        let line = Self::line(name, right);
        self.allowed.contains(&line)
    }
}
