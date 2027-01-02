// SPDX-License-Identifier: GPL-3.0-or-later
//! The top of the page "Look": a preview, the three designs, and the choices most people make first.

use gtk::accessible::Property;
use gtk::{gdk, prelude::*};
use iterum_components::{Theme, palette};
use iterum_schema::Value;
use iterum_ui::controls::fact;
use iterum_ui::mini::{self, DESIGNS};
use iterum_ui::{Live, theme, tr, tr_later, try_on};

const ACCENTS: [(&str, &str); 6] = [
    ("#F2B01E", tr_later("Amber")),
    ("#FF6B4A", tr_later("Coral")),
    ("#FF4F8B", tr_later("Pink")),
    ("#A970FF", tr_later("Purple")),
    ("#4A8DFF", tr_later("Blue")),
    ("#18B7A6", tr_later("Teal")),
];

fn set(live: &Live, part: &str, key: &str, v: Value) {
    if let Err(e) = live.set(part, key, Some(v)) {
        eprintln!("{e}");
    }
}

/// A setting of the theme without what is only tried out at the moment.
fn chosen(live: &Live, key: &str) -> String {
    thread_local!(static LAST: std::cell::RefCell<std::collections::HashMap<String, String>> = std::cell::RefCell::default());
    // While something is tried out, it stays what it was before.
    if live.with(iterum_config::Config::is_preview)
        && let Some(v) = LAST.with_borrow(|l| l.get(key).cloned())
    {
        return v;
    }
    let now = match live.value("theme", key) {
        Value::Text(t) => t,
        _ => String::new(),
    };
    LAST.with_borrow_mut(|l| l.insert(key.into(), now.clone()));
    now
}

pub fn card(rows: impl IntoIterator<Item = gtk::ListBoxRow>) -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    l.add_css_class("card");
    for r in rows {
        l.append(&r);
    }
    l
}

/// A slider without numbers. `now` reads the setting, and `change` writes it.
fn slider(live: &Live, name: &str, most: f64, now: impl Fn(&Live) -> f64 + 'static, change: impl Fn(&Live, f64) + 'static) -> gtk::Scale {
    let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, most, 1.0);
    s.set_width_request(190);
    s.set_valign(gtk::Align::Center);
    s.update_property(&[Property::Label(name)]);
    s.set_value(now(live));
    let l = live.clone();
    s.connect_change_value(move |_, _, v| {
        change(&l, v.clamp(0.0, most).round());
        gtk::glib::Propagation::Proceed
    });
    let (l, w) = (live.clone(), s.downgrade());
    live.follow(&s, move |_| {
        if let Some(s) = w.upgrade() {
            let v = now(&l);
            // Not while it is being dragged to a value that is still on its way.
            if (s.value() - v).abs() > 1.0 {
                s.set_value(v);
            }
        }
    });
    s
}

fn switch(live: &Live, name: &str, now: impl Fn(&Live) -> bool + 'static, change: impl Fn(&Live, bool) + 'static) -> gtk::Switch {
    let s = gtk::Switch::builder().active(now(live)).valign(gtk::Align::Center).build();
    s.update_property(&[Property::Label(name)]);
    let l = live.clone();
    s.connect_state_set(move |_, on| {
        if now(&l) != on {
            change(&l, on);
        }
        gtk::glib::Propagation::Proceed
    });
    s
}

fn designs(live: &Live) -> gtk::Box {
    let big = mini::mini(live, "", (260, 219), 13.0);
    big.set_hexpand(true);
    big.add_css_class("large");
    let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).homogeneous(true).hexpand(true).build();
    let mut buttons: Vec<(&str, gtk::ToggleButton)> = Vec::new();
    for (id, name) in DESIGNS {
        let line = gtk::Box::builder().spacing(12).build();
        line.append(&mini::mini(live, id, (86, 54), 8.0));
        let l = gtk::Label::builder().label(name).xalign(0.0).build();
        l.add_css_class("heading");
        line.append(&l);
        let b = gtk::ToggleButton::builder().child(&line).build();
        b.add_css_class("style");
        b.update_property(&[Property::Label(name)]);
        b.set_group(buttons.first().map(|(_, b)| b));
        list.append(&b);
        buttons.push((id, b));
    }
    // A style from an add-on is none of the three.
    let other = gtk::ToggleButton::new();
    other.set_group(buttons.first().map(|(_, b)| b));
    let all = buttons.clone();
    let mark = {
        let live = live.clone();
        move || {
            let base = chosen(&live, "base");
            all.iter().find(|(id, _)| *id == base).map_or(&other, |(_, b)| b).set_active(true);
        }
    };
    mark();
    for (id, b) in buttons {
        try_on::on(live, &b, move || vec![try_on::change("theme", "base", Value::Text(id.into()))]);
        let live = live.clone();
        b.connect_toggled(move |b| {
            // What is only looked at marks nothing as chosen.
            if b.is_active() && chosen(&live, "base") != id {
                live.end_preview();
                set(&live, "theme", "base", Value::Text(id.into()));
            }
        });
    }
    live.follow(&list, move |c| {
        if c.contains(&"theme") {
            mark();
        }
    });
    let hero = iterum_ui::fold::beside(&big, &list, 14, 220);
    hero.add_css_class("hero");
    hero
}

fn accents(live: &Live) -> gtk::Box {
    let row = gtk::Box::builder().spacing(1).valign(gtk::Align::Center).build();
    row.add_css_class("swatches");
    let none = gtk::ToggleButton::new();
    let mut all = vec![];
    for (color, name) in ACCENTS {
        let b = gtk::ToggleButton::builder().child(&mini::dot(live, color)).tooltip_text(tr(name)).build();
        b.update_property(&[Property::Label(&format!("{}: {}", tr("Accent colour"), tr(name)))]);
        b.set_group(Some(&none));
        row.append(&b);
        all.push((color, b));
    }
    // Any other colour.
    let own = gtk::ColorDialogButton::builder().dialog(&gtk::ColorDialog::builder().with_alpha(false).build()).build();
    own.set_tooltip_text(Some(&tr("Another colour")));
    own.update_property(&[Property::Label(&tr("Another colour"))]);
    let buttons = all.clone();
    let (l, picker) = (live.clone(), own.clone());
    let mark = move || {
        let now = chosen(&l, "accent");
        buttons.iter().find(|(c, _)| c.eq_ignore_ascii_case(&now)).map_or(&none, |(_, b)| b).set_active(true);
        if !l.with(iterum_config::Config::is_preview)
            && let Ok(c) = gdk::RGBA::parse(theme::look(&l).theme.accent)
            && picker.rgba() != c
        {
            picker.set_rgba(&c);
        }
    };
    mark();
    for (color, b) in all {
        try_on::on(live, &b, move || vec![try_on::change("theme", "accent", Value::Text(color.into()))]);
        let live = live.clone();
        b.connect_toggled(move |b| {
            if b.is_active() && !chosen(&live, "accent").eq_ignore_ascii_case(color) {
                live.end_preview();
                set(&live, "theme", "accent", Value::Text(color.into()));
            }
        });
    }
    let l = live.clone();
    own.connect_rgba_notify(move |b| {
        let c = b.rgba();
        let v = |x: f32| (x * 255.0).round() as u8;
        let hex = format!("#{:02X}{:02X}{:02X}", v(c.red()), v(c.green()), v(c.blue()));
        if !theme::look(&l).theme.accent.eq_ignore_ascii_case(&hex) {
            set(&l, "theme", "accent", Value::Text(hex));
        }
    });
    row.append(&own);
    live.follow(&row, move |c| {
        if c.contains(&"theme") || c.contains(&"wallpaper") {
            mark();
        }
    });
    row
}

pub fn top(live: &Live) -> Vec<gtk::Widget> {
    let scheme = mini::seg(
        live,
        &tr("Colours"),
        &[("light", tr("Light")), ("dark", tr("Dark")), ("auto", tr("Sun"))],
        |l| match l.value("theme", "scheme") {
            Value::Text(t) => t,
            _ => String::new(),
        },
        |l, v| set(l, "theme", "scheme", Value::Text(v.into())),
    );
    // How much shines through. 60 is what the glass designs start with.
    let glass = slider(
        live,
        &tr("Glass"),
        100.0,
        |l| ((0.86 - l.get::<Theme>().opacity) / 0.0058).clamp(0.0, 100.0),
        |l, v| set(l, "theme", "opacity", Value::Float(((0.86 - v * 0.0058) * 100.0).round() / 100.0)),
    );
    let corners = slider(
        live,
        &tr("Corners"),
        34.0,
        |l| f64::from(l.get::<iterum_components::Windows>().corner_radius),
        |l, v| set(l, "windows", "corner-radius", Value::Int(v as i64)),
    );
    let glass_row = fact(&tr("Glass"), &tr("How much shines through panels"), &glass);
    let (l, row) = (live.clone(), glass_row.downgrade());
    // Nothing shines through the flat look.
    let show = move || {
        if let Some(r) = row.upgrade() {
            r.set_visible(l.get::<Theme>().material == iterum_components::Material::Glass);
        }
    };
    show();
    live.follow(&glass_row, move |_| show());
    let first = card([
        fact(&tr("Accent colour"), &tr("For buttons and what is chosen"), &accents(live)),
        fact(&tr("Colours"), &tr("Light, dark, or with the sun"), &scheme),
        glass_row,
        fact(&tr("Corners"), &tr("How round windows are"), &corners),
    ]);
    let from_picture = switch(
        live,
        &tr("Colours from the wallpaper"),
        |l| l.get::<Theme>().accent == palette::FROM_WALLPAPER,
        |l, on| {
            let now = theme::look(l).theme.accent;
            set(l, "theme", "accent", Value::Text(if on { palette::FROM_WALLPAPER.into() } else { now }));
        },
    );
    let tiles = switch(
        live,
        &tr("Arrange windows by themselves"),
        |l| l.value("tiling", "layout") != Value::Text("floating".into()),
        |l, on| set(l, "tiling", "layout", Value::Text(if on { "dwindle" } else { "floating" }.into())),
    );
    for (s, now) in [
        (&from_picture, Box::new(|l: &Live| l.get::<Theme>().accent == palette::FROM_WALLPAPER) as Box<dyn Fn(&Live) -> bool>),
        (&tiles, Box::new(|l: &Live| l.value("tiling", "layout") != Value::Text("floating".into()))),
    ] {
        let (l, w) = (live.clone(), s.downgrade());
        live.follow(s, move |_| {
            if let Some(s) = w.upgrade() {
                s.set_active(now(&l));
            }
        });
    }
    let second = card([
        fact(&tr("Shortcuts"), &tr("Any set works with any design"), &mini::shortcuts(live)),
        fact(&tr("Colours from the wallpaper"), &tr("They follow the picture"), &from_picture),
        fact(&tr("Arrange windows by themselves"), &tr("Tiles instead of overlapping"), &tiles),
        crate::cost::row(live),
    ]);
    let css = iterum_ui::controls::css_note(
        live,
        vec![("theme", "accent"), ("theme", "scheme"), ("theme", "opacity"), ("windows", "corner-radius"), ("tiling", "layout")],
    );
    vec![
        designs(live).upcast(),
        iterum_ui::keys::offer(live).upcast(),
        css.upcast(),
        iterum_ui::readable::note(live).upcast(),
        first.upcast(),
        second.upcast(),
        crate::my_looks::page(live),
    ]
}
