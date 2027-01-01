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
    /// Those that stand on the desktop instead of the bar: the name, and how far from the left and from the top, each from 0 to 100, such as "world-clock 90 10".
    #[setting(node = "desktop", default = Vec::new(), title = "On the desktop")]
    pub desktop: Vec<String>,
}

impl Addons {
    pub fn is_on(&self, name: &str) -> bool {
        self.used.iter().any(|u| u == name)
    }

    /// Where it stands on the desktop, each from 0 to 1. `None` when it is on the bar.
    pub fn place(&self, name: &str) -> Option<(f64, f64)> {
        let line = self.desktop.iter().find(|l| l.split_whitespace().next() == Some(name))?;
        let at = |i: usize| line.split_whitespace().nth(i).and_then(|n| n.parse::<f64>().ok()).filter(|n| n.is_finite());
        Some((at(1).unwrap_or(50.0).clamp(0.0, 100.0) / 100.0, at(2).unwrap_or(50.0).clamp(0.0, 100.0) / 100.0))
    }

    /// Puts it on the desktop, or with `None` back on the bar.
    #[must_use]
    pub fn placed(&self, name: &str, at: Option<(f64, f64)>) -> Self {
        let mut new = self.clone();
        new.desktop.retain(|l| l.split_whitespace().next() != Some(name));
        if let Some((x, y)) = at {
            let n = |v: f64| (v.clamp(0.0, 1.0) * 1000.0).round() / 10.0;
            new.desktop.push(format!("{name} {} {}", n(x), n(y)));
        }
        new
    }

    pub fn line(name: &str, (kind, what): (&str, &str)) -> String {
        format!("{name} {kind} {what}").trim_end().to_string()
    }

    pub fn allows(&self, name: &str, right: (&str, &str)) -> bool {
        let line = Self::line(name, right);
        self.allowed.contains(&line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_desktop_is_kept_and_taken_back() {
        let set = Addons { used: vec!["clock".into()], ..Addons::default() };
        assert_eq!(set.place("clock"), None);
        let there = set.placed("clock", Some((0.9, 0.12345)));
        assert_eq!(there.desktop, ["clock 90 12.3"]);
        let (x, y) = there.place("clock").unwrap();
        assert!((x - 0.9).abs() < 1e-9 && (y - 0.123).abs() < 1e-9);
        assert_eq!(there.placed("clock", Some((2.0, -1.0))).desktop, ["clock 100 0"], "never off the screen");
        assert_eq!(there.placed("clock", None), set);
        let odd = Addons { desktop: vec!["clock nan".into(), "clocks 1 1".into()], ..Addons::default() };
        assert_eq!(odd.place("clock"), Some((0.5, 0.5)));
    }
}
