// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds the rules for a window and works out how it should look.

use iterum_components::{Desktops, PanelRule, TitleBar, WindowRule, Windows};
use iterum_schema::Gradient;
use regex_lite::Regex;

/// `firefox`, `steam_app_*` or `/^(mpv|vlc)$/`. Capital letters don't matter.
pub fn matches(pattern: &str, text: &str) -> bool {
    if let Some(r) = pattern.strip_prefix('/').and_then(|p| p.strip_suffix('/')) {
        return Regex::new(&format!("(?i){r}")).is_ok_and(|r| r.is_match(text));
    }
    let (pattern, text) = (pattern.to_lowercase(), text.to_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else { return rest.is_empty() };
    for p in parts {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// What rules can ask about a window.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    pub app: &'a str,
    pub title: &'a str,
    pub tag: &'a str,
    pub x11: bool,
    pub focused: bool,
    pub floating: bool,
    pub desktop: u32,
    pub desktop_name: &'a str,
}

fn fits(r: &WindowRule, w: &Facts<'_>) -> bool {
    let text = |p: &Option<String>, t: &str| p.as_ref().is_none_or(|p| matches(p, t));
    let flag = |p: Option<bool>, v: bool| p.is_none_or(|p| p == v);
    // A rule without any condition would hit every window, almost certainly by mistake.
    let empty = r.app.is_none()
        && r.title.is_none()
        && r.tagged.is_none()
        && r.x11.is_none()
        && r.focused.is_none()
        && r.is_floating.is_none()
        && r.on_desktop.is_none();
    !empty
        && text(&r.app, w.app)
        && text(&r.title, w.title)
        && text(&r.tagged, w.tag)
        && flag(r.x11, w.x11)
        && flag(r.focused, w.focused)
        && flag(r.is_floating, w.floating)
        && r.on_desktop.as_ref().is_none_or(|d| *d == w.desktop.to_string() || (!w.desktop_name.is_empty() && matches(d, w.desktop_name)))
}

macro_rules! overlay {
    ($into:ident, $from:ident: $($field:ident)*) => { $(if $from.$field.is_some() { $into.$field.clone_from(&$from.$field); })* };
}

/// All rules that fit, as one. Later ones win.
pub fn combined(rules: &[WindowRule], window: &Facts<'_>) -> WindowRule {
    let mut out = WindowRule::default();
    for r in rules.iter().filter(|r| fits(r, window)) {
        overlay!(out, r: floating width height x y center min_width min_height max_width max_height desktop hidden_desktop screen maximized fullscreen
            focus_on_open focusable allow_focus_stealing always_on_top all_desktops opacity opacity_inactive border_width border_active border_inactive corner_radius
            title_bar shadow blur dim dim_around animate hide_from_sharing keep_awake allow_tearing keep_aspect allow_grabbing_keys scroll_speed tag);
    }
    out
}

/// Which way to turn a rule for the panel: later ones win.
pub fn panel(rules: &[PanelRule], name: &str) -> PanelRule {
    let mut out = PanelRule::default();
    for r in rules.iter().filter(|r| matches(&r.name, name)) {
        overlay!(out, r: blur blur_from_opacity animate dim_behind hide_from_sharing order);
    }
    out
}

/// How a window is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub border: i32,
    pub border_color: Gradient,
    pub radius: i32,
    pub opacity: f64,
    pub dim: f64,
    pub shadow: Option<[f32; 4]>,
    pub glow: Option<[f32; 4]>,
    pub blur: bool,
    pub title: i32,
    /// The buttons lie on the program's own top row, which is this high.
    pub over: i32,
}

/// What the window is doing, for its look.
#[derive(Clone, Copy, Debug, Default)]
pub struct Situation {
    pub focused: bool,
    pub fullscreen: bool,
    /// Fills its screen, so corners and shadow would only leave holes.
    pub fills: bool,
    /// The program draws its own title bar.
    pub own_title: bool,
    /// The program comes with the system and knows how to leave room for the buttons.
    pub ours: bool,
}

pub fn style(w: &Windows, t: &TitleBar, desktop: &iterum_components::DesktopRule, r: &WindowRule, s: Situation) -> Style {
    let color = |c: &str| iterum_schema::parse_color(c);
    let square = s.fullscreen || s.fills;
    let opacity = if s.fullscreen {
        r.opacity.unwrap_or(w.opacity_fullscreen)
    } else if s.focused {
        r.opacity.unwrap_or(w.opacity_active)
    } else {
        r.opacity_inactive.or(r.opacity).unwrap_or(w.opacity_inactive)
    };
    let border = if square { 0 } else { r.border_width.or(desktop.border_width).unwrap_or(w.border_width) as i32 };
    let border_color = if s.focused {
        r.border_active.clone().unwrap_or_else(|| w.border_active.clone())
    } else {
        r.border_inactive.clone().unwrap_or_else(|| w.border_inactive.clone())
    };
    let shadow = !square && r.shadow.or(desktop.shadow).unwrap_or(w.shadow);
    let title = !s.fullscreen && !s.own_title && r.title_bar.or(desktop.title_bar).unwrap_or(t.enabled);
    let merged = t.merged && s.ours;
    Style {
        border,
        border_color,
        radius: if square { 0 } else { r.corner_radius.or(desktop.corner_radius).unwrap_or(w.corner_radius) as i32 },
        opacity,
        dim: if s.focused || r.dim == Some(false) || s.fullscreen { 0.0 } else { w.dim_inactive },
        shadow: if shadow { color(if s.focused { &w.shadow_color } else { &w.shadow_color_inactive }) } else { None },
        glow: if w.glow && s.focused && !square { color(&w.glow_color) } else { None },
        blur: w.blur && opacity < 1.0 && r.blur != Some(false) || r.blur == Some(true),
        title: if title && !merged { t.height as i32 } else { 0 },
        over: if title && merged { t.merged_height() as i32 } else { 0 },
    }
}

/// Finds a desktop from what a user wrote: a number, a name, next, previous or last.
pub fn desktop_number(to: &str, now: u32, last: u32, count: u32, s: &Desktops) -> Option<u32> {
    let wrap = |n: i64| {
        let count = i64::from(count.max(1));
        if (1..=count).contains(&n) {
            Some(n as u32)
        } else if n > count && s.automatic {
            Some(count as u32 + 1)
        } else if s.wrap {
            Some(((n - 1).rem_euclid(count) + 1) as u32)
        } else {
            None
        }
    };
    match to {
        "next" => wrap(i64::from(now) + 1),
        "previous" => wrap(i64::from(now) - 1),
        "last" => Some(last),
        _ => to
            .parse()
            .ok()
            .filter(|n| (1..=100).contains(n))
            .or_else(|| s.names.iter().position(|n| n.eq_ignore_ascii_case(to)).map(|i| i as u32 + 1)),
    }
}

#[cfg(test)]
mod tests {
    use iterum_components::DesktopRule;

    use super::*;

    #[test]
    fn patterns() {
        for (p, t, want) in [
            ("firefox", "Firefox", true),
            ("firefox", "firefox-nightly", false),
            ("firefox*", "firefox-nightly", true),
            ("*player*", "Media Player 2", true),
            ("a*b*c", "aXbXc", true),
            ("a*b*c", "aXcXb", false),
            ("*", "", true),
            ("", "", true),
            ("", "x", false),
            ("/^(mpv|vlc)$/", "VLC", true),
            ("/^(mpv|vlc)$/", "vlc2", false),
            ("/(/", "(", false),
            ("a*a", "a", false),
        ] {
            assert_eq!(matches(p, t), want, "{p} on {t}");
        }
    }

    #[test]
    fn later_rules_win_and_empty_ones_do_nothing() {
        let rules = [
            WindowRule { opacity: Some(0.1), ..Default::default() },
            WindowRule { app: Some("mpv".into()), floating: Some(true), opacity: Some(0.5), ..Default::default() },
            WindowRule { app: Some("m*".into()), opacity: Some(0.8), ..Default::default() },
            WindowRule { app: Some("mpv".into()), focused: Some(true), border_width: Some(9), ..Default::default() },
        ];
        let r = combined(&rules, &Facts { app: "mpv", ..Default::default() });
        assert_eq!((r.floating, r.opacity, r.border_width), (Some(true), Some(0.8), None));
        assert_eq!(combined(&rules, &Facts { app: "other", ..Default::default() }), WindowRule::default());
    }

    #[test]
    fn looks() {
        let (w, t, d, r) = (
            Windows { opacity_inactive: 0.9, dim_inactive: 0.2, ..Default::default() },
            TitleBar::default(),
            DesktopRule::default(),
            WindowRule::default(),
        );
        let on = style(&w, &t, &d, &r, Situation { focused: true, ..Default::default() });
        assert_eq!((on.opacity, on.dim, on.title, on.radius, on.blur), (1.0, 0.0, 32, 8, false));
        let off = style(&w, &t, &d, &r, Situation::default());
        assert_eq!((off.opacity, off.dim, off.blur), (0.9, 0.2, true));
        let full = style(&w, &t, &d, &r, Situation { fullscreen: true, focused: true, ..Default::default() });
        assert_eq!((full.border, full.radius, full.title, full.shadow), (0, 0, 0, None));
        let own = style(&w, &t, &d, &r, Situation { own_title: true, ..Default::default() });
        assert_eq!(own.title, 0);
    }

    #[test]
    fn desktops() {
        let mut s = Desktops { names: vec!["Work".into(), "Games".into()], ..Default::default() };
        let go = |to: &str, now, s: &Desktops| desktop_number(to, now, 3, 4, s);
        assert_eq!(go("2", 1, &s), Some(2));
        assert_eq!(go("games", 1, &s), Some(2));
        assert_eq!(go("next", 4, &s), None);
        assert_eq!(go("previous", 1, &s), None);
        assert_eq!(go("last", 1, &s), Some(3));
        assert_eq!(go("nowhere", 1, &s), None);
        s.wrap = true;
        assert_eq!(go("next", 4, &s), Some(1));
        assert_eq!(go("previous", 1, &s), Some(4));
        s.automatic = true;
        assert_eq!(go("next", 4, &s), Some(5));
    }
}
