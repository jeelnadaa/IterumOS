// SPDX-License-Identifier: GPL-3.0-or-later
//! "Pull it into shape" (SPEC section 5.11): a chosen part has handles. Pulling its edge makes a bar thicker, pulling a
//! corner makes it rounder, and the number is shown while one pulls.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use iterum_schema::{Kind, Value};
use iterum_ui::tr;

use crate::shell;

type At = (i32, i32, i32, i32);

/// How large a handle is.
pub const SIZE: i32 = 18;

/// Where a handle is, which setting it changes, and how: by so much for each pixel to the right and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub part: &'static str,
    pub key: &'static str,
    pub x: i32,
    pub y: i32,
    across: f64,
    down: f64,
}

/// The handles of a part that is at `at` on a screen of this size.
pub fn handles(component: &str, at: At, screen: (i32, i32)) -> Vec<Handle> {
    let (x, y, w, h) = at;
    let upright = h > w;
    let (left, top) = (x + w / 2 < screen.0 / 2, y + h / 2 < screen.1 / 2);
    // The edge that looks to the middle of the screen. Pulling it there makes the part thicker.
    let edge = |part, key, share: f64| {
        if upright {
            Handle { part, key, x: if left { x + w } else { x }, y: y + h / 2, across: if left { share } else { -share }, down: 0.0 }
        } else {
            Handle { part, key, x: x + w / 2, y: if top { y + h } else { y }, across: 0.0, down: if top { share } else { -share } }
        }
    };
    match component {
        "taskbar" => vec![edge("taskbar", "height", 1.0), {
            // Away from the edge of the screen it floats.
            let e = edge("taskbar", "margin", 1.0);
            if upright { Handle { y: y + h / 4, ..e } } else { Handle { x: x + w / 4, ..e } }
        }],
        "menu-bar" => vec![edge("menu-bar", "height", 1.0)],
        "dock" => vec![edge("dock", "icon-size", 1.0)],
        "desktop-strip" => vec![edge("desktop-strip", "width", 1.0)],
        // The letters are about half as wide as they are high, and there are five of them.
        "desktop-clock" => vec![Handle { part: "desktop-clock", key: "size", x: x + w, y: y + h, across: 0.4, down: 0.4 }],
        "windows" => vec![
            Handle { part: "windows", key: "corner-radius", x: x + 14, y: y + 14, across: 0.5, down: 0.5 },
            Handle { part: "windows", key: "border-width", x: x + w, y: y + h / 2, across: 0.25, down: 0.0 },
            Handle { part: "windows", key: "gap-inner", x: x + w / 2, y: y + h, across: 0.0, down: 0.5 },
        ],
        "title-bar" => vec![Handle { part: "title-bar", key: "height", x: x + w / 2, y: y + h, across: 0.0, down: 1.0 }],
        "notifications" => vec![Handle { part: "notifications", key: "width", x, y: y + h / 2, across: -1.0, down: 0.0 }],
        _ => vec![],
    }
}

/// What the setting becomes after pulling this far.
fn pulled(start: f64, h: &Handle, (dx, dy): (f64, f64), kind: &Kind) -> Option<Value> {
    let Kind::Int { min, max, .. } = kind else { return None };
    Some(Value::Int(((start + dx * h.across + dy * h.down).round() as i64).clamp(*min, *max)))
}

/// Makes the handle. `busy` is set while it is pulled, so that nobody takes it away meanwhile.
pub fn make(h: Handle, busy: Rc<Cell<bool>>) -> gtk::Widget {
    let all = gtk::Box::builder().width_request(SIZE).height_request(SIZE).build();
    all.add_css_class("pull");
    let info = iterum_components::all().into_iter().find(|i| i.name == h.part).expect("a part");
    let setting = info.setting(h.key).expect("a setting");
    let words = tr(setting.title);
    all.set_tooltip_text(Some(&format!("{}: {words}", tr("Pull"))));
    all.set_cursor_from_name(Some(match (h.across != 0.0, h.down != 0.0) {
        (true, true) => "nwse-resize",
        (true, false) => "ew-resize",
        _ => "ns-resize",
    }));
    let number = gtk::Label::new(None);
    let bubble = gtk::Popover::builder().child(&number).autohide(false).can_focus(false).position(gtk::PositionType::Top).build();
    bubble.set_parent(&all);
    let b = bubble.clone();
    all.connect_destroy(move |_| b.unparent());
    let drag = gtk::GestureDrag::new();
    let start = Rc::new(RefCell::new(0.0));
    let (s, flag) = (start.clone(), busy.clone());
    drag.connect_drag_begin(move |g, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        flag.set(true);
        *s.borrow_mut() = match shell().live.value(h.part, h.key) {
            Value::Int(i) => i as f64,
            Value::Float(f) => f,
            _ => 0.0,
        };
    });
    let (b, s) = (bubble.clone(), start);
    drag.connect_drag_update(move |_, dx, dy| {
        let Some(v) = pulled(*s.borrow(), &h, (dx, dy), &setting.kind) else { return };
        if let Value::Int(i) = v {
            number.set_label(&format!("{words}: {i} px"));
            b.popup();
        }
        let live = &shell().live;
        if live.value(h.part, h.key) != v
            && let Err(e) = live.set(h.part, h.key, Some(v))
        {
            eprintln!("{e}");
        }
    });
    drag.connect_drag_end(move |_, _, _| {
        bubble.popdown();
        busy.set(false);
    });
    all.add_controller(drag);
    all.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulling_towards_the_middle_makes_it_thicker() {
        let screen = (1280, 800);
        for (at, towards) in [
            ((0, 752, 1280, 48), (0.0, -10.0)),
            ((0, 0, 1280, 48), (0.0, 10.0)),
            ((0, 0, 48, 800), (10.0, 0.0)),
            ((1232, 0, 48, 800), (-10.0, 0.0)),
        ] {
            let all = handles("taskbar", at, screen);
            let h = all.iter().find(|h| h.key == "height").unwrap();
            let k = Kind::Int { min: 24, max: 96, step: 1, unit: "px" };
            assert_eq!(pulled(48.0, h, towards, &k), Some(Value::Int(58)), "{at:?}");
            assert_eq!(pulled(48.0, h, (-towards.0 * 9.0, -towards.1 * 9.0), &k), Some(Value::Int(24)), "never below the least");
            // On the edge that looks to the middle.
            assert!((h.x == 48 || h.x == 1232 || h.x == 640) && (h.y == 752 || h.y == 48 || h.y == 400), "{h:?}");
        }
    }

    #[test]
    fn every_handle_has_a_whole_number_to_change() {
        for part in ["taskbar", "menu-bar", "dock", "desktop-strip", "desktop-clock", "windows", "title-bar", "notifications"] {
            let all = handles(part, (100, 100, 300, 50), (1280, 800));
            assert!(!all.is_empty());
            for h in all {
                let i = iterum_components::all().into_iter().find(|i| i.name == h.part).unwrap();
                assert!(matches!(i.setting(h.key).unwrap().kind, Kind::Int { .. }), "{}.{}", h.part, h.key);
            }
        }
        assert!(handles("wallpaper", (0, 0, 9, 9), (9, 9)).is_empty());
    }
}
