// SPDX-License-Identifier: GPL-3.0-or-later
//! Shortcuts of the user on top of a ready-made set (SPEC section 4, "Changing shortcuts"). Everything here works on
//! complete lists. The config then writes down only what is different from the set.

use iterum_config::{Change, Config};
use iterum_schema::Choice;
use iterum_schema::{Component, Value};

use crate::{Action, Bind, Shortcuts, Theme};

/// The ready-made sets, as they are called in `theme.shortcuts`, and how they are called on the screen.
pub const SETS: [(&str, &str); 4] = [("windows", "Windows"), ("mac", "Mac"), ("iterum", "IterumOS"), ("tiling", "Tiling")];

impl Bind {
    /// Whether both do the same thing, whatever the keys are.
    pub fn same_job(&self, o: &Self) -> bool {
        (self.action, &self.to, &self.app, &self.run, self.mode.as_str()) == (o.action, &o.to, &o.app, &o.run, o.mode.as_str())
            && (self.amount - o.amount).abs() < f64::EPSILON
            && self.then == o.then
    }

    /// Whether both are pressed in the same way.
    pub fn same_keys(&self, o: &Self) -> bool {
        self.keys.eq_ignore_ascii_case(&o.keys) && self.on == o.on && self.mode == o.mode
    }
}

/// One of several things that a shortcut does in a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Seconds.
    Wait(f64),
    /// Only what it does is set, and no keys.
    Do(Bind),
}

/// Reads one, such as `desktop 2` or `open firefox`.
pub fn step(text: &str) -> Result<Step, String> {
    let (name, rest) = text.trim().split_once(char::is_whitespace).unwrap_or((text.trim(), ""));
    let rest = rest.trim();
    if name == "wait" {
        let n = if rest.is_empty() { Ok(1.0) } else { rest.parse::<f64>() };
        return n
            .ok()
            .filter(|n| (0.0..=60.0).contains(n))
            .map(Step::Wait)
            .ok_or_else(|| format!("\"wait\" needs seconds up to 60, not \"{rest}\"."));
    }
    let action = Action::parse(name).ok_or_else(|| format!("There is no action \"{name}\". See: iterumctl actions"))?;
    let mut b = Bind { action, ..Bind::default() };
    match action {
        Action::Open => b.app = rest.into(),
        Action::Run => b.run = rest.into(),
        _ => b.to = rest.into(),
    }
    Ok(Step::Do(b))
}

/// The same as text, for the file.
pub fn step_text(s: &Step) -> String {
    match s {
        Step::Wait(n) => format!("wait {n}"),
        Step::Do(b) => format!("{} {}{}{}", b.action.as_str(), b.app, b.run, b.to).trim().to_string(),
    }
}

/// Under which heading a shortcut stands.
pub fn group(b: &Bind) -> &'static str {
    use Action as A;
    match b.action {
        A::Open | A::OpenPinned | A::Run | A::StartMenu | A::AppGrid | A::Search | A::RunDialog | A::ToggleDock => "Open and find",
        A::SwitchWindows | A::SwitchApps | A::SwitchAppWindows | A::Overview | A::AppOverview | A::Focus => "Switch windows",
        A::Close | A::QuitApp | A::ForceQuit | A::Minimize | A::HideApp | A::HideOthers | A::ShowDesktop => "Close and hide",
        A::Desktop
        | A::NewDesktop
        | A::CloseDesktop
        | A::MoveToDesktop
        | A::SendToDesktop
        | A::HiddenDesktop
        | A::MoveToHiddenDesktop
        | A::AllDesktops => "Desktops",
        A::FocusScreen | A::MoveToScreen | A::MoveDesktopToScreen | A::DisplayMode | A::ScreensOff => "Screens",
        A::Layout
        | A::ToggleFloating
        | A::ToggleSplit
        | A::NextSplit
        | A::MainSize
        | A::MainCount
        | A::MakeMain
        | A::ColumnWidth
        | A::ToggleTabs
        | A::NextTab
        | A::PreviousTab
        | A::MoveIntoTabs
        | A::MoveOutOfTabs
        | A::LockTabs => "Tiling",
        A::Screenshot => "Screenshots",
        A::ClipboardHistory | A::EmojiPicker | A::KeyboardLayout | A::SendKeys | A::TypeText => "Typing",
        A::Zoom | A::ScreenKeyboard | A::ScreenReader => "Seeing and hearing",
        A::VolumeUp
        | A::VolumeDown
        | A::VolumeMute
        | A::MicrophoneMute
        | A::BrightnessUp
        | A::BrightnessDown
        | A::MediaPlay
        | A::MediaNext
        | A::MediaPrevious => "Sound and light",
        A::QuickSettings
        | A::NotificationCenter
        | A::SystemMenu
        | A::Settings
        | A::Shortcuts
        | A::Customize
        | A::DesktopMenu
        | A::Tour
        | A::Mode
        | A::ReloadConfig
        | A::Lock
        | A::PowerMenu
        | A::Sleep
        | A::LogOut => "This PC",
        _ => "Arrange windows",
    }
}

/// The headings in the order they are shown.
pub const GROUPS: [&str; 12] = [
    "Open and find",
    "Switch windows",
    "Arrange windows",
    "Close and hide",
    "Desktops",
    "Tiling",
    "Screens",
    "Screenshots",
    "Typing",
    "This PC",
    "Sound and light",
    "Seeing and hearing",
];

/// One line of the menu. Two ways to do the same thing share one, and so do "Desktop 1" to "Desktop 9".
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The same thing, with each of these.
    Same(Vec<Bind>),
    /// A row of numbers, from the first to the last.
    Numbers(Vec<Bind>),
}

/// Splits `Super+1` into what is held and the key.
fn held(b: &Bind) -> (&str, &str) {
    b.keys.rsplit_once('+').filter(|(_, k)| !k.is_empty()).unwrap_or(("", &b.keys))
}

/// From how many numbers on they share a line.
const ROW: usize = 3;

pub fn lines<'a>(all: impl IntoIterator<Item = &'a Bind>) -> Vec<Line> {
    let numbered = |b: &Bind| b.to.parse::<u32>().is_ok() && b.name.contains(&b.to) && held(b).1.parse::<u32>().is_ok();
    let alike = |a: &Bind, b: &Bind| {
        numbered(a)
            && numbered(b)
            && a.action == b.action
            && held(a).0 == held(b).0
            && a.name.replacen(&a.to, "", 1) == b.name.replacen(&b.to, "", 1)
    };
    let mut found: Vec<Line> = Vec::new();
    for b in all {
        let place = found.iter_mut().find_map(|l| match l {
            Line::Same(x) if x[0].same_job(b) && x[0].name == b.name => Some(x),
            Line::Numbers(x) if alike(&x[0], b) => Some(x),
            _ => None,
        });
        match place {
            Some(x) => x.push(b.clone()),
            None if numbered(b) => found.push(Line::Numbers(vec![b.clone()])),
            None => found.push(Line::Same(vec![b.clone()])),
        }
    }
    // One or two numbers are no row, and say more on their own.
    found
        .into_iter()
        .flat_map(|l| match l {
            Line::Numbers(x) if x.len() < ROW => x.into_iter().map(|b| Line::Same(vec![b])).collect(),
            l => vec![l],
        })
        .collect()
}

/// What to do with the user's own ones when another set is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replace {
    /// The new set as it is.
    All,
    /// Only those that are still as in the set before.
    Unchanged,
}

/// Those that aren't as in the set. Ones that only were taken away don't show here, see [`taken`].
pub fn own<'a>(set: &'a [Bind], now: &'a [Bind]) -> impl Iterator<Item = &'a Bind> {
    now.iter().filter(move |b| b.action != Action::None && !set.contains(b))
}

/// Things of the set that no key does any more.
pub fn taken<'a>(set: &'a [Bind], now: &'a [Bind]) -> impl Iterator<Item = &'a Bind> {
    set.iter().filter(move |s| s.action != Action::None && !now.iter().any(|n| n.same_job(s)))
}

/// The list after another set was chosen.
pub fn onto(old: &[Bind], now: &[Bind], new: &[Bind], what: Replace) -> Vec<Bind> {
    if what == Replace::All {
        return new.to_vec();
    }
    let mine: Vec<&Bind> = own(old, now).collect();
    let gone: Vec<&Bind> = taken(old, now).collect();
    // Moved to other keys, and not just added to those of the set.
    let moved = |b: &Bind| mine.iter().any(|m| m.same_job(b)) && !now.iter().any(|n| n.same_job(b) && old.contains(n));
    let stays = |b: &&Bind| !moved(b) && !mine.iter().any(|m| m.same_keys(b)) && !gone.iter().any(|g| g.same_job(b));
    new.iter().filter(stays).chain(mine.iter().copied()).cloned().collect()
}

/// What these keys do already, other than `but`.
pub fn in_use<'a>(now: &'a [Bind], keys: &Bind, but: Option<&Bind>) -> Option<&'a Bind> {
    now.iter().find(|b| b.action != Action::None && b.same_keys(keys) && Some(*b) != but)
}

/// Whether these keys are needed for typing. As a shortcut they would work in no program any more.
pub fn for_typing(keys: &str) -> bool {
    let Ok(c) = iterum_schema::keys::parse(keys) else { return false };
    let [logo, ctrl, alt, _] = c.modifiers;
    let alone = ["Space", "Enter", "Tab", "Backspace", "Delete", "Left", "Right", "Up", "Down", "Home", "End"];
    !(logo || ctrl || alt) && (c.key.chars().count() == 1 || alone.contains(&c.key.as_str()))
}

/// Gives something new keys. They are taken away from whatever had them.
pub fn moved(now: &[Bind], which: &Bind, keys: &str) -> Vec<Bind> {
    let new = Bind { keys: keys.into(), ..which.clone() };
    now.iter().filter(|b| *b == which || !b.same_keys(&new)).map(|b| if b == which { new.clone() } else { b.clone() }).collect()
}

/// Something as it is in the set, with the keys it has there. Whatever the user gave those keys to loses them.
pub fn reset(set: &[Bind], now: &[Bind], which: &Bind) -> Vec<Bind> {
    let back: Vec<&Bind> = set.iter().filter(|s| s.same_job(which) || s.same_keys(which)).collect();
    now.iter().filter(|b| !b.same_job(which) && !back.iter().any(|s| s.same_keys(b))).chain(back.iter().copied()).cloned().collect()
}

/// The set that is in use: the chosen one, or that of the desktop style.
pub fn set_in_use(t: &Theme) -> &str {
    if t.shortcuts.is_empty() { &t.base } else { &t.shortcuts }
}

/// What a ready-made set has. `None` when there is none with that name.
pub fn of_set(c: &Config, name: &str) -> Option<Vec<Bind>> {
    let all = c.of_theme(name, "shortcuts", "bind")?;
    Some(Shortcuts::from_values(&[("bind", all)].into()).binds)
}

/// Writes a complete list down.
pub fn change(all: &[Bind]) -> Change {
    let value = Shortcuts { binds: all.to_vec() }.values().remove("bind");
    Change { component: "shortcuts".into(), key: "bind".into(), value }
}

/// Chooses another set. One step in the history, whatever it replaced.
pub fn choose(c: &mut Config, name: &str, what: Replace) -> Result<(), String> {
    let new = of_set(c, name).ok_or_else(|| format!("There is no set \"{name}\". There are: {}.", SETS.map(|s| s.0).join(", ")))?;
    let old = of_set(c, set_in_use(&c.get::<Theme>())).unwrap_or_default();
    let all = onto(&old, &c.get::<Shortcuts>().binds, &new, what);
    let set = |component: &str, key: &str, value| Change { component: component.into(), key: key.into(), value };
    let mut first = vec![set("theme", "shortcuts", Some(Value::Text(name.into())))];
    if what == Replace::All {
        // It is part of the set: which key is Cmd.
        first.push(set("keyboard", "cmd-key", None));
    }
    // Only what is different from the set is written down, so the set has to be chosen first.
    c.apply_in_turn("Shortcuts", &[first, vec![change(&all)]]).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(keys: &str, action: Action, to: &str) -> Bind {
        Bind { keys: keys.into(), action, to: to.into(), ..Bind::default() }
    }

    fn windows() -> Vec<Bind> {
        vec![b("Super+E", Action::Open, "files"), b("Super+L", Action::Lock, ""), b("Super+D", Action::ShowDesktop, "")]
    }

    fn mac() -> Vec<Bind> {
        vec![
            b("Alt+E", Action::Open, "files"),
            b("Ctrl+Q", Action::Lock, ""),
            b("F11", Action::ShowDesktop, ""),
            b("F3", Action::Overview, ""),
        ]
    }

    fn keys(all: &[Bind], a: Action) -> Vec<&str> {
        all.iter().filter(|b| b.action == a).map(|b| b.keys.as_str()).collect()
    }

    #[test]
    fn a_new_set_leaves_what_was_changed() {
        // Files were moved, the lock was taken away, and the rest is as it was.
        let now = vec![b("Super+F", Action::Open, "files"), b("Super+D", Action::ShowDesktop, "")];
        let new = onto(&windows(), &now, &mac(), Replace::Unchanged);
        assert_eq!(keys(&new, Action::Open), ["Super+F"], "not doubled on the key of the new set");
        assert!(keys(&new, Action::Lock).is_empty(), "what was taken away stays away");
        assert_eq!(keys(&new, Action::ShowDesktop), ["F11"]);
        assert_eq!(keys(&new, Action::Overview), ["F3"]);
        assert_eq!(onto(&windows(), &now, &mac(), Replace::All), mac());
    }

    #[test]
    fn back_and_forth_ends_where_it_began() {
        let now = vec![b("Super+F", Action::Open, "files"), b("Super+L", Action::Lock, ""), b("Super+D", Action::ShowDesktop, "")];
        let there = onto(&windows(), &now, &mac(), Replace::Unchanged);
        let mut back = onto(&mac(), &there, &windows(), Replace::Unchanged);
        let mut now = now;
        back.sort_by(|a, b| a.keys.cmp(&b.keys));
        now.sort_by(|a, b| a.keys.cmp(&b.keys));
        assert_eq!(back, now);
    }

    #[test]
    fn everything_has_a_heading() {
        for a in <Action as iterum_schema::Choice>::ALL {
            let g = group(&b("F1", *a, ""));
            assert!(GROUPS.contains(&g), "{g}");
        }
    }

    #[test]
    fn steps_say_the_same_as_text() {
        for t in ["wait 1.5", "desktop 2", "open org.iterum.Files", "run echo a; echo \"b c\"", "maximize", "type-text Hello there"] {
            assert_eq!(step_text(&step(t).unwrap()), t);
        }
        assert_eq!(step("wait"), Ok(Step::Wait(1.0)));
        assert!(step("wait long").is_err() && step("wait 900").is_err() && step("jump").is_err() && step("").is_err());
    }

    #[test]
    fn what_belongs_together_shares_a_line() {
        let named = |keys: &str, action, to: &str, name: &str| Bind { name: name.into(), ..b(keys, action, to) };
        let all = [
            named("Super+S", Action::Search, "", "Search"),
            named("Super+1", Action::Desktop, "1", "Desktop 1"),
            named("Super+Shift+1", Action::MoveToDesktop, "1", "Move to desktop 1"),
            named("Super+2", Action::Desktop, "2", "Desktop 2"),
            named("Super+Shift+2", Action::MoveToDesktop, "2", "Move to desktop 2"),
            named("Super+0", Action::Desktop, "10", "Desktop 10"),
            named("Super+Q", Action::Search, "", "Search"),
            named("Super+M", Action::ShowDesktop, "", "Minimize all"),
            named("Super+D", Action::ShowDesktop, "", "Show the desktop"),
        ];
        let got = lines(&all);
        assert_eq!(got[0], Line::Same(vec![all[0].clone(), all[6].clone()]));
        assert_eq!(got[1], Line::Numbers(vec![all[1].clone(), all[3].clone(), all[5].clone()]));
        // Two numbers stay two lines, and two names for one thing stay two, too.
        assert_eq!(got.len(), 6);
        let n: usize = got
            .iter()
            .map(|l| match l {
                Line::Same(x) | Line::Numbers(x) => x.len(),
            })
            .sum();
        assert_eq!(n, all.len(), "nothing is lost");
    }

    #[test]
    fn letters_stay_letters() {
        for k in ["A", "Shift+A", "1", "Space", "Enter", "/"] {
            assert!(for_typing(k), "{k}");
        }
        for k in ["Super+A", "Ctrl+Shift+A", "Alt+Space", "F5", "Print", "XF86AudioMute", "Super"] {
            assert!(!for_typing(k), "{k}");
        }
    }

    #[test]
    fn a_second_key_is_no_move() {
        let mut now = windows();
        now.push(b("F9", Action::Open, "files"));
        let new = onto(&windows(), &now, &mac(), Replace::Unchanged);
        assert_eq!(keys(&new, Action::Open), ["Alt+E", "F9"]);
        // The user's own wins where the new set has the same keys.
        let now = vec![b("F3", Action::Lock, "")];
        let new = onto(&[], &now, &mac(), Replace::Unchanged);
        assert_eq!((keys(&new, Action::Lock), keys(&new, Action::Overview)), (vec!["F3"], vec![]));
    }

    #[test]
    fn moving_and_going_back() {
        let w = windows();
        assert_eq!(in_use(&w, &b("super+l", Action::None, ""), None).map(|b| b.action), Some(Action::Lock));
        assert_eq!(in_use(&w, &w[1], Some(&w[1])), None);
        let now = moved(&w, &w[0], "Super+L");
        assert_eq!((keys(&now, Action::Open), keys(&now, Action::Lock)), (vec!["Super+L"], vec![]), "taken from the lock");
        assert_eq!(own(&w, &now).count(), 1);
        assert_eq!(taken(&w, &now).map(|b| b.action).collect::<Vec<_>>(), [Action::Lock]);
        let back = reset(&w, &now, &now[0]);
        assert_eq!(keys(&back, Action::Open), ["Super+E"]);
        let back = reset(&w, &back, &w[1]);
        assert_eq!(own(&w, &back).count() + taken(&w, &back).count(), 0);
    }
}
