// SPDX-License-Identifier: GPL-3.0-or-later
//! A small picture of a design on its own wallpaper: two windows, and what is around them.
//! Settings and the first start show it.

use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use gtk::gdk_pixbuf::Pixbuf;
use gtk::{cairo, gio, glib, prelude::*};
use iterum_components::{Theme, Wallpaper, palette};
use iterum_schema::parse_color;

use crate::{Live, theme};

/// The designs with their names, as people see them.
pub const DESIGNS: [(&str, &str); 3] = [("windows", "Windows"), ("mac", "Mac"), ("iterum", "IterumOS")];

fn rounded(cx: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cx.new_sub_path();
    cx.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cx.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cx.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cx.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    cx.close_path();
}

fn paint(cx: &cairo::Context, color: &str, alpha: f64) {
    let c = parse_color(color).unwrap_or([0.5, 0.5, 0.5, 1.0]);
    cx.set_source_rgba(c[0].into(), c[1].into(), c[2].into(), f64::from(c[3]) * alpha);
}

/// `design` is a name from [`DESIGNS`], or empty for how the desktop looks now.
pub fn mini(live: &Live, design: &'static str, (width, height): (i32, i32), radius: f64) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(width).content_height(height).build();
    area.set_accessible_role(gtk::AccessibleRole::Presentation);
    area.add_css_class("mini");
    let picture: Rc<RefCell<Option<(String, Pixbuf)>>> = Rc::default();
    let (l, shown) = (live.clone(), picture.clone());
    area.set_draw_func(move |_, cx, w, h| {
        let look = theme::look(&l);
        let now = design.is_empty();
        let base = if now { look.theme.base.clone() } else { design.to_string() };
        // Everything is measured on a picture 160 wide and 100 high.
        let (w, h) = (f64::from(w), f64::from(h));
        let (u, v) = (w / 160.0, h / 100.0);
        rounded(cx, 0.0, 0.0, w, h, radius);
        cx.clip();
        paint(cx, "#223A5C", 1.0);
        let _ = cx.paint();
        if let Some((_, p)) = &*shown.borrow() {
            let k = (w / f64::from(p.width())).max(h / f64::from(p.height()));
            let _ = cx.save();
            cx.translate((w - f64::from(p.width()) * k) / 2.0, (h - f64::from(p.height()) * k) / 2.0);
            cx.scale(k, k);
            cx.set_source_pixbuf(p, 0.0, 0.0);
            let _ = cx.paint();
            let _ = cx.restore();
        }
        let boxed = |x: f64, y: f64, a: f64, b: f64, r: f64, color: &str, alpha: f64| {
            rounded(cx, x * u, y * v, a * u, b * v, r * u);
            paint(cx, color, alpha);
            let _ = cx.fill();
        };
        let (sheet, sign) = if look.dark { ("#1B2028", "#E9EEF5") } else { ("#FFFFFF", "#FFFFFF") };
        let accent = look.theme.accent.as_str();
        let round = if base == "mac" { 6.0 } else { 3.0 };
        boxed(26.0, 20.0, 78.0, 50.0, round, sheet, 0.85);
        boxed(54.0, 32.0, 80.0, 50.0, round, sheet, 0.85);
        match base.as_str() {
            "mac" => {
                for (i, c) in ["#FF5F57", "#FEBC2E", "#28C840"].iter().enumerate() {
                    boxed(59.0 + 6.0 * i as f64, 36.0, 3.6, 3.6, 1.8, c, 1.0);
                }
                boxed(0.0, 0.0, 160.0, 7.0, 0.0, sheet, 0.85);
                boxed(44.0, 86.0, 72.0, 11.0, 4.0, sheet, 0.85);
                for i in 0..6 {
                    boxed(49.0 + 11.0 * f64::from(i), 88.0, 7.0, 7.0, 2.0, if i == 0 { accent } else { sign }, 1.0);
                }
            }
            "iterum" => {
                let own = Wallpaper { picture: "cello".into(), ..Wallpaper::default() };
                let p = if now { look.palette.clone() } else { palette::palette(&own, look.dark, |_| None) };
                cx.set_fill_rule(cairo::FillRule::EvenOdd);
                cx.rectangle(0.0, 0.0, w, h);
                rounded(cx, 10.0 * u, 2.0 * v, w - 12.0 * u, h - 4.0 * v, 4.0 * u);
                paint(cx, &p.frame, 1.0);
                let _ = cx.fill();
                cx.set_fill_rule(cairo::FillRule::Winding);
                let accent = if now { accent } else { &p.accent };
                boxed(12.0, 5.0, 1.4, 60.0, 0.7, "#FFFFFF", 0.44);
                boxed(12.0, 5.0, 1.4, 30.0, 0.7, accent, 1.0);
                for i in 0..7 {
                    boxed(2.6, 6.0 + 8.0 * i as f64, 5.0, 5.0, 1.2, &p.icons[i % 4], 1.0);
                }
                rounded(cx, 54.0 * u, 32.0 * v, 80.0 * u, 50.0 * v, 4.0 * u);
                paint(cx, accent, 1.0);
                cx.set_line_width(1.4 * u);
                let _ = cx.stroke();
            }
            _ => {
                boxed(6.0, 87.0, 148.0, 10.0, 4.0, sheet, 0.85);
                for i in 0..7 {
                    boxed(54.0 + 8.0 * f64::from(i), 89.5, 5.0, 5.0, 1.4, if i == 0 { accent } else { sign }, 1.0);
                }
            }
        }
    });
    let load = {
        let (live, area) = (live.clone(), area.downgrade());
        move || {
            let (t, own) = (live.get::<Theme>(), live.get::<Wallpaper>());
            let paper = match design {
                "" => own,
                d if d == t.base => own,
                "mac" => Wallpaper { picture: "evening".into(), ..Wallpaper::default() },
                "iterum" => Wallpaper { picture: "cello".into(), ..Wallpaper::default() },
                _ => Wallpaper { picture: Wallpaper::default().picture, ..Wallpaper::default() },
            };
            let file = palette::file(&paper, theme::is_dark(&t));
            let key = file.as_ref().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            if let Some(a) = area.upgrade() {
                a.queue_draw();
            }
            if picture.borrow().as_ref().is_some_and(|(k, _)| *k == key) {
                return;
            }
            let (Some(file), slot, area) = (file, picture.clone(), area.clone()) else { return };
            glib::spawn_future_local(async move {
                let read = gio::spawn_blocking(move || {
                    let p = Pixbuf::from_file_at_scale(file, 960, 600, true).ok()?;
                    Some((p.read_pixel_bytes(), p.has_alpha(), p.bits_per_sample(), p.width(), p.height(), p.rowstride()))
                });
                let Ok(Some((bytes, alpha, bits, w, h, row))) = read.await else { return };
                let p = Pixbuf::from_bytes(&bytes, gtk::gdk_pixbuf::Colorspace::Rgb, alpha, bits, w, h, row);
                slot.replace(Some((key, p)));
                if let Some(a) = area.upgrade() {
                    a.queue_draw();
                }
            });
        }
    };
    load();
    live.follow(&area, move |_| load());
    area
}

/// A dot with a colour, for choosing it. The chosen one has a ring. In the flat design it is a
/// square with soft corners, as in the logo.
pub fn dot(live: &Live, color: &str) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(34).content_height(34).build();
    let c = color.to_string();
    let l = live.clone();
    a.set_draw_func(move |a, cx, w, h| {
        let flat = l.get::<Theme>().material == iterum_components::Material::Flat;
        let (x, y) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
        let chosen = a.parent().is_some_and(|p| p.state_flags().contains(gtk::StateFlags::CHECKED));
        rounded(cx, x - 13.0, y - 13.0, 26.0, 26.0, if flat { 7.0 } else { 13.0 });
        paint(cx, &c, 1.0);
        let _ = cx.fill_preserve();
        if flat {
            cx.new_path();
        }
        let g = cairo::RadialGradient::new(x - 4.7, y - 6.2, 0.0, x - 4.7, y - 6.2, 11.0);
        g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.6);
        g.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        let _ = cx.set_source(&g);
        let _ = cx.fill();
        if chosen {
            rounded(cx, x - 16.0, y - 16.0, 32.0, 32.0, if flat { 9.0 } else { 16.0 });
            paint(cx, &c, 1.0);
            cx.set_line_width(2.0);
            let _ = cx.stroke();
        }
    });
    a
}

/// A row of words of which one is chosen. `now` says which, and is asked again when settings change.
pub fn seg(
    live: &Live,
    name: &str,
    all: &[(&str, String)],
    now: impl Fn(&Live) -> String + 'static,
    set: impl Fn(&Live, &str) + 'static,
) -> gtk::Box {
    let b = gtk::Box::builder().valign(gtk::Align::Center).halign(gtk::Align::End).build();
    b.add_css_class("seg");
    let set = Rc::new(set);
    let quiet = Rc::new(std::cell::Cell::new(false));
    let mut buttons: Vec<(String, gtk::ToggleButton)> = Vec::new();
    for (id, words) in all {
        let t = gtk::ToggleButton::builder().label(words).build();
        t.update_property(&[gtk::accessible::Property::Label(&format!("{name}: {words}"))]);
        t.set_group(buttons.first().map(|(_, b)| b));
        let (id, live, set, quiet) = (id.to_string(), live.clone(), set.clone(), quiet.clone());
        t.connect_toggled({
            let id = id.clone();
            move |t| {
                if t.is_active() && !quiet.get() {
                    set(&live, &id);
                }
            }
        });
        b.append(&t);
        buttons.push((id, t));
    }
    let l = live.clone();
    let refresh = move || {
        let v = now(&l);
        quiet.set(true);
        if let Some((_, t)) = buttons.iter().find(|(id, _)| *id == v) {
            t.set_active(true);
        }
        quiet.set(false);
    };
    refresh();
    live.follow(&b, move |_| refresh());
    b
}

/// Which set of shortcuts is used. Until one is chosen it is that of the design.
pub fn shortcuts(live: &Live) -> gtk::Box {
    seg(
        live,
        &crate::tr("Shortcuts"),
        &[("windows", "Windows".into()), ("mac", "macOS".into()), ("iterum", "IterumOS".into())],
        |l| {
            let t = l.get::<Theme>();
            if t.shortcuts.is_empty() { t.base } else { t.shortcuts }
        },
        |l, v| {
            if let Err(e) = l.set("theme", "shortcuts", Some(crate::Value::Text(v.into()))) {
                eprintln!("{e}");
            }
        },
    )
}
