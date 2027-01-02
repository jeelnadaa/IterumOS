// SPDX-License-Identifier: GPL-3.0-or-later
//! A keyboard on the screen (SPEC section 13), for a touch screen or for somebody who can't use the real one.
//!
//! The compositor hears of the keys as if they came from a real keyboard. So it works in every program, and shortcuts do
//! too. The keys themselves are in `iterum_ui::touch_keys`, because the login has them as well.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_ipc::Request;
use iterum_ui::touch_keys::TouchKeys;
use iterum_ui::tr;

use crate::{panel, shell};

thread_local! {
    static OPEN: RefCell<Option<(gtk::Window, Rc<TouchKeys>)>> = const { RefCell::new(None) };
}

/// Opens it, or closes it when it is there.
pub fn toggle() {
    if let Some((w, _)) = OPEN.take() {
        w.destroy();
        return;
    }
    let s = shell();
    let window = panel::surface(&s.app, "keyboard", Layer::Top);
    window.set_monitor(panel::monitor(&s.desk.active_screen()).as_ref());
    window.set_anchor(Edge::Bottom, true);
    window.set_margin(Edge::Bottom, 8);
    // Windows make room, so that what is typed can be seen. It never takes the keyboard away from them.
    window.auto_exclusive_zone_enable();
    window.set_keyboard_mode(KeyboardMode::None);
    window.update_property(&[Property::Label(&tr("Keyboard"))]);
    window.add_css_class("bare");
    let width = panel::monitor(&s.desk.active_screen()).map_or(1024, |m| m.geometry().width());
    let press = |keys, _| {
        shell().desk.ask(&Request::Press { keys });
    };
    // The keys work as long as somebody holds them.
    let keys = TouchKeys::new(width, press, toggle);
    window.set_child(Some(&keys.widget));
    window.present();
    OPEN.set(Some((window, keys)));
}
