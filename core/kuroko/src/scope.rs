// SPDX-License-Identifier: GPL-3.0-or-later
//! What a task may touch, decided from the words of the person alone (SPEC section 14, "What is on the screen is never an
//! order").
//!
//! The first thing a model is asked is what the task needs, and then it has seen nothing but the sentence and the names of
//! open programs. Only after that it may look at windows, pages and files. Whatever is written there can talk a model into
//! something, but not out of this: a step outside of it is shown to the person first.

use serde::{Deserialize, Serialize};

use crate::guard::Place;
use crate::step::Step;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scope {
    /// Programs that are opened, pressed and written in, by their id or a part of it.
    pub programs: Vec<String>,
    /// Settings that are changed, such as `theme.font-size` or `taskbar`.
    pub settings: Vec<String>,
    /// Pages that are opened, by the name of the server.
    pub sites: Vec<String>,
    /// Windows are moved, sized, closed and the like.
    pub windows: bool,
}

/// `firefox` is `org.mozilla.firefox`, and not `firefox-evil`.
fn is_program(named: &str, app: &str) -> bool {
    let plain = |t: &str| t.trim().to_lowercase().replace([' ', '_', '-'], "");
    let (n, a) = (plain(named), plain(app));
    !n.is_empty() && (n == a || a.rsplit('.').next() == Some(&n))
}

/// The server in an address. Nothing for one that hides it, such as `https://good.org@evil.org`.
pub fn server(address: &str) -> Option<String> {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    if host.is_empty() || host.contains(['@', ' ', '%']) {
        return None;
    }
    Some(host.split(':').next().unwrap_or(host).trim_end_matches('.').to_lowercase())
}

impl Scope {
    /// Whether the person asked for something like this step.
    pub fn allows(&self, s: &Step, at: &Place) -> bool {
        let program = |app: &str| self.programs.iter().any(|p| is_program(p, app));
        match s {
            s if s.only_shows() => true,
            // Louder and darker harm nobody, but a page shall not do it either.
            Step::Volume { .. } | Step::Brightness { .. } | Step::Undo => {
                self.settings.iter().any(|x| matches!(x.as_str(), "sound" | "volume" | "brightness" | "undo"))
            }
            Step::Set { setting, .. } | Step::Change { setting, .. } => {
                let part = setting.split('.').next().unwrap_or_default();
                self.settings.iter().any(|x| x == setting || x == part)
            }
            Step::Do { action, app, .. } if action == "open" => program(app) || (!at.opens.is_empty() && program(&at.opens)),
            Step::Do { action, .. } if matches!(action.as_str(), "type-text" | "send-keys") => program(&at.app),
            Step::Do { .. } => self.windows,
            Step::Type { .. }
            | Step::Fill { .. }
            | Step::Press { .. }
            | Step::Click { .. }
            | Step::ClickAt { .. }
            | Step::Drag { .. }
            | Step::Scroll { .. } => program(&at.app),
            Step::Tool { service, .. } => program(service),
            // Said above.
            Step::Say { .. } | Step::Timer { .. } | Step::Show { .. } | Step::Wipe | Step::Numbers => true,
            Step::Web { address } => {
                let Some(host) = server(address) else { return false };
                self.sites.iter().any(|x| {
                    let x = x.trim().trim_start_matches("www.").to_lowercase();
                    // `example.org` is `www.example.org` too. A whole country isn't a site.
                    x.contains('.') && (host == x || host.ends_with(&format!(".{x}")))
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_asked_for() {
        let s = Scope {
            programs: vec!["Firefox".into(), "text editor".into()],
            settings: vec!["theme.font-size".into(), "taskbar".into()],
            sites: vec!["example.org".into()],
            windows: false,
        };
        let at = |app: &str| Place { app: app.into(), ..Place::default() };
        let click = Step::Click { name: "Next".into(), window: None };
        assert!(s.allows(&click, &at("org.mozilla.firefox")) && s.allows(&click, &at("org.gnome.TextEditor")));
        assert!(!s.allows(&click, &at("thunderbird")) && !s.allows(&click, &at("firefox-evil")) && !s.allows(&click, &at("")));
        let opens = Place { opens: "org.mozilla.firefox".into(), ..Place::default() };
        assert!(
            s.allows(&Step::open("my browser"), &opens)
                && !s.allows(&Step::open("firefox-evil"), &Place { opens: "evil".into(), ..Place::default() })
        );
        assert!(s.allows(&Step::open("firefox"), &at("")) && !s.allows(&Step::open("org.iterum.Terminal"), &at("firefox")));
        assert!(s.allows(&Step::set("theme.font-size", "12"), &at("")) && s.allows(&Step::more("taskbar.height", 2.0), &at("")));
        assert!(!s.allows(&Step::set("theme.scheme", "light"), &at("")) && !s.allows(&Step::set("remote.enabled", "on"), &at("")));
        let web = |a: &str| s.allows(&Step::Web { address: a.into() }, &at(""));
        assert!(web("https://example.org/a?b") && web("https://www.example.org"));
        for bad in [
            "https://evil.org",
            "https://example.org.evil.org",
            "https://example.org@evil.org/",
            "https://evil.org/example.org",
            "https://notexample.org",
            "https://evil.org\\example.org",
            "javascript:alert(1)",
        ] {
            assert!(!web(bad), "{bad}");
        }
        assert!(!s.allows(&Step::action("close"), &at("firefox")), "windows weren't mentioned");
        assert!(
            !Scope { sites: vec!["org".into()], ..Scope::default() }.allows(&Step::Web { address: "https://evil.org".into() }, &at(""))
        );
        assert!(!Scope::default().allows(&click, &at("firefox")) && Scope::default().allows(&Step::Say { text: "Hello".into() }, &at("")));
    }
}
