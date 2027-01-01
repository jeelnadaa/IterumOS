// SPDX-License-Identifier: GPL-3.0-or-later
//! How shortcuts look: each key as a key, in the shape and colours of the theme. And choosing another set of them.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, prelude::*};
use iterum_components::keys::{Replace, SETS, choose, of_set, own, set_in_use, taken};
use iterum_components::{Action, Bind, Shortcuts, Theme};
use iterum_schema::Choice;

use crate::{Live, tr};

/// What is printed on the key. People from Windows and from a Mac know the same key by other names.
fn cap(key: &str, mac: bool) -> String {
    match key {
        // The signs that are printed on a Mac's keys.
        "Super" if mac => "⌘".into(),
        "Ctrl" if mac => "⌃".into(),
        "Alt" if mac => "⌥".into(),
        "Shift" if mac => "⇧".into(),
        "Super" => "Win".into(),
        "Left" => "←".into(),
        "Right" => "→".into(),
        "Up" => "↑".into(),
        "Down" => "↓".into(),
        "Return" => "Enter".into(),
        "plus" => "+".into(),
        "minus" => "−".into(),
        "MouseLeft" => tr("Left click"),
        "MouseRight" => tr("Right click"),
        "MouseMiddle" => tr("Middle click"),
        "MouseBack" => tr("Back button"),
        "MouseForward" => tr("Forward button"),
        "WheelUp" => format!("{} ↑", tr("Wheel")),
        "WheelDown" => format!("{} ↓", tr("Wheel")),
        "WheelLeft" => format!("{} ←", tr("Wheel")),
        "WheelRight" => format!("{} →", tr("Wheel")),
        // What is printed on these differs from keyboard to keyboard, so they have the name of what is drawn there.
        "XF86AudioRaiseVolume" => format!("{} +", tr("Volume")),
        "XF86AudioLowerVolume" => format!("{} −", tr("Volume")),
        "XF86AudioMute" => tr("Mute"),
        "XF86AudioMicMute" => tr("Microphone"),
        "XF86MonBrightnessUp" => format!("{} +", tr("Light")),
        "XF86MonBrightnessDown" => format!("{} −", tr("Light")),
        "XF86AudioPlay" => "⏯".into(),
        "XF86AudioNext" => "⏭".into(),
        "XF86AudioPrev" => "⏮".into(),
        "XF86PowerOff" => "⏻".into(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.strip_prefix("XF86").unwrap_or(k).to_string(),
    }
}

/// The keys one by one. In `Super++` the last plus is a key.
fn split(keys: &str) -> Vec<String> {
    let keys = keys.strip_suffix("++").map_or_else(|| keys.to_string(), |k| format!("{k}+plus"));
    keys.split('+').filter(|k| !k.is_empty()).map(str::to_string).collect()
}

/// The same in the order in which they are written. The key itself stays last.
fn in_order(keys: &str, mac: bool) -> Vec<String> {
    let mut keys = split(keys);
    if mac {
        keys.sort_by_key(|k| ["Ctrl", "Alt", "Shift", "Super"].iter().position(|m| m == k).unwrap_or(4));
    }
    keys
}

/// The keys of a shortcut, such as `Super+E`, one beside the other.
pub fn caps(keys: &str, mac: bool) -> gtk::Box {
    let all = gtk::Box::builder().spacing(3).valign(gtk::Align::Center).build();
    let keys = in_order(keys, mac);
    for (i, k) in keys.iter().enumerate() {
        let l = gtk::Label::builder().label(cap(k, mac)).single_line_mode(true).build();
        l.add_css_class("keycap");
        if i + 1 == keys.len() {
            l.add_css_class("last");
        }
        all.append(&l);
    }
    all
}

/// The same in words, for a screen reader and for searching.
pub fn spoken(keys: &str, mac: bool) -> String {
    let word = |k: &String| match k.as_str() {
        "Super" if mac => "Cmd".to_string(),
        "Ctrl" | "Alt" | "Shift" => k.clone(),
        _ => cap(k, mac),
    };
    in_order(keys, mac).iter().map(word).collect::<Vec<_>>().join(" ")
}

/// The sign and the name of a group of shortcuts.
pub fn sign(group: &str) -> (&'static str, String) {
    match group {
        "Open and find" => ("system-search-symbolic", tr("Open and find")),
        "Switch windows" => ("focus-windows-symbolic", tr("Switch windows")),
        "Arrange windows" => ("view-grid-symbolic", tr("Arrange windows")),
        "Close and hide" => ("window-close-symbolic", tr("Close and hide")),
        "Desktops" => ("view-paged-symbolic", tr("Desktops")),
        "Tiling" => ("view-dual-symbolic", tr("Tiling")),
        "Screens" => ("video-display-symbolic", tr("Screens")),
        "Screenshots" => ("camera-photo-symbolic", tr("Screenshots")),
        "Typing" => ("input-keyboard-symbolic", tr("Typing")),
        "This PC" => ("emblem-system-symbolic", tr("This PC")),
        "Sound and light" => ("audio-volume-high-symbolic", tr("Sound and light")),
        "Seeing and hearing" => ("preferences-desktop-accessibility-symbolic", tr("Seeing and hearing")),
        _ => ("starred-symbolic", tr("Your own")),
    }
}

/// Why these keys can't be given to anything.
pub fn no_good(keys: &str) -> Option<String> {
    iterum_components::keys::for_typing(keys).then(|| tr("This key is needed for typing. Hold Win, Ctrl or Alt together with it."))
}

/// What a shortcut does, in words: the user's own, those of the set, or those of the action.
pub fn title(b: &Bind) -> String {
    let words = plain_title(b);
    if b.mode.is_empty() { words } else { format!("{words} ({})", b.mode) }
}

fn plain_title(b: &Bind) -> String {
    if !b.name.is_empty() {
        return tr(&b.name);
    }
    let action = Action::OPTIONS.iter().find(|o| o.value == b.action.as_str()).map_or_else(String::new, |o| tr(o.title));
    match b.action {
        Action::Open if !b.app.is_empty() => {
            let app = gio_unix::DesktopAppInfo::new(&format!("{}.desktop", b.app));
            format!("{}: {}", tr("Open"), app.map_or_else(|| b.app.clone(), |a| a.name().to_string()))
        }
        Action::Run => b.run.clone(),
        _ if !b.to.is_empty() => format!("{action}: {}", b.to),
        _ => action,
    }
}

/// Whether the keys have the names of a Mac.
pub fn is_mac(live: &Live) -> bool {
    set_in_use(&live.get::<Theme>()) == "mac"
}

fn take(live: &Live, name: &str, what: Replace) {
    if let Err(e) = live.change(|c| choose(c, name, what)) {
        eprintln!("shortcuts: {e}");
    }
}

/// Chooses another set. When some shortcuts are the user's own, it asks what becomes of them.
pub fn ask_for_set(from: &impl IsA<gtk::Widget>, live: &Live, name: &str, after: impl Fn() + 'static) {
    let theme = live.get::<Theme>();
    if set_in_use(&theme) == name {
        return;
    }
    let set = live.with(|c| of_set(c, set_in_use(&theme))).unwrap_or_default();
    let now = live.get::<Shortcuts>().binds;
    let mine = own(&set, &now).count() + taken(&set, &now).count();
    if mine == 0 {
        take(live, name, Replace::Unchanged);
        return after();
    }
    let title = SETS.iter().find(|s| s.0 == name).map_or(name, |s| s.1);
    let q = gtk::AlertDialog::builder()
        .message(format!("{} {title}", tr("Shortcuts of")))
        .detail(crate::tr_n("You changed one shortcut. Should it stay?", "You changed {} shortcuts. Should they stay?", mine as u32))
        .buttons([tr("Cancel"), tr("Replace all"), tr("Keep mine")])
        .cancel_button(0)
        .default_button(2)
        .modal(true)
        .build();
    let (live, name) = (live.clone(), name.to_string());
    q.choose(from.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |r| {
        match r {
            Ok(1) => take(&live, &name, Replace::All),
            Ok(2) => take(&live, &name, Replace::Unchanged),
            _ => {}
        }
        after();
    });
}

/// After another theme was chosen: a button for its shortcuts. It is only there while they are others than in use.
pub fn offer(live: &Live) -> gtk::Box {
    let all = gtk::Box::builder().spacing(12).visible(false).build();
    all.add_css_class("offer");
    let l = gtk::Label::builder().xalign(0.0).hexpand(true).wrap(true).build();
    let b = gtk::Button::builder().valign(gtk::Align::Center).build();
    all.append(&l);
    all.append(&b);
    let show = {
        let (live, all, b) = (live.clone(), all.downgrade(), b.clone());
        Rc::new(move || {
            let Some(all) = all.upgrade() else { return };
            let theme = live.get::<Theme>();
            let its = SETS.iter().find(|s| s.0 == theme.base).filter(|s| s.0 != set_in_use(&theme));
            all.set_visible(its.is_some());
            if let Some((_, name)) = its {
                l.set_label(&tr("Your shortcuts stayed as they are."));
                b.set_label(&format!("{} {name}", tr("Use those of")));
            }
        })
    };
    show();
    let (l2, s) = (live.clone(), show.clone());
    b.connect_clicked(move |b| {
        let s = s.clone();
        ask_for_set(b, &l2, &l2.get::<Theme>().base, move || s());
    });
    live.follow(&all, move |changed| {
        if changed.contains(&"theme") {
            show();
        }
    });
    all
}

/// The ready-made sets side by side.
pub fn sets(live: &Live) -> gtk::Box {
    let all = gtk::Box::builder().valign(gtk::Align::Center).build();
    all.add_css_class("seg");
    all.update_property(&[Property::Label(&tr("Shortcuts"))]);
    // In a narrow window they stand in two lines.
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(2)
        .max_children_per_line(SETS.len() as u32)
        .accessible_role(gtk::AccessibleRole::Group)
        .build();
    all.append(&flow);
    let buttons: Rc<Vec<(&str, gtk::ToggleButton)>> = Rc::new(
        SETS.iter()
            .map(|(id, name)| {
                let b = gtk::ToggleButton::builder().child(&gtk::Label::new(Some(&tr(name)))).build();
                b.update_property(&[Property::Label(&format!("{}: {name}", tr("Shortcuts")))]);
                flow.append(&gtk::FlowBoxChild::builder().focusable(false).child(&b).build());
                (*id, b)
            })
            .collect(),
    );
    let show = {
        let (live, buttons) = (live.clone(), buttons.clone());
        Rc::new(move || {
            let theme = live.get::<Theme>();
            for (id, b) in buttons.iter() {
                b.set_active(*id == set_in_use(&theme));
            }
        })
    };
    show();
    for (id, b) in buttons.iter() {
        let (live, show, id) = (live.clone(), show.clone(), *id);
        b.connect_clicked(move |b| {
            // It shows what is really in use, also while the question is open.
            show();
            let show = show.clone();
            ask_for_set(b, &live, id, move || show());
        });
    }
    live.follow(&all, move |changed| {
        if changed.contains(&"theme") {
            show();
        }
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plus_is_a_key_too() {
        assert_eq!(split("Super++"), ["Super", "plus"]);
        assert_eq!(split("Ctrl+Shift+E"), ["Ctrl", "Shift", "E"]);
        assert_eq!(split("Super"), ["Super"]);
        assert_eq!(in_order("Super+Ctrl+Q", true), ["Ctrl", "Super", "Q"]);
        assert_eq!(in_order("Super+Ctrl+Q", false), ["Super", "Ctrl", "Q"]);
    }
}
