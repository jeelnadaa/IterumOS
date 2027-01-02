// SPDX-License-Identifier: GPL-3.0-or-later
//! What is shown while the PC starts: it plays here before it is put in place (SPEC section 5.8).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{cairo, gio, glib, prelude::*};
use iter::splash;
use iter::system::Root;
use iterum_components::BootAnimation;
use iterum_pictures::boot::{Look, frame, pictures};
use iterum_ui::controls::fact;
use iterum_ui::{Live, tr};

use crate::look::card;

/// As in boot/iterum.script, for a screen of 1920 × 1080: points for each unit of the logo.
const UNIT: f64 = 2.5;

struct Preview {
    area: gtk::DrawingArea,
    look: RefCell<Option<Look>>,
    drawn: RefCell<(i32, HashMap<String, cairo::ImageSurface>)>,
    began: Cell<i64>,
    now: Cell<f64>,
    /// Shows the question for the disk password.
    asks: Cell<bool>,
}

/// GTK draws with cairo, which wants blue first and colours already weakened by their opacity.
fn surface(p: &image::RgbaImage) -> Option<cairo::ImageSurface> {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let mut s = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    let row = s.stride() as usize;
    {
        let mut d = s.data().ok()?;
        for (x, y, c) in p.enumerate_pixels() {
            let a = u32::from(c[3]);
            let weak = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
            let at = y as usize * row + x as usize * 4;
            d[at..at + 4].copy_from_slice(&[weak(c[2]), weak(c[1]), weak(c[0]), c[3]]);
        }
    }
    Some(s)
}

/// The name of the system. Without the installed parts, such as in a test, an empty picture.
fn name() -> image::DynamicImage {
    let folder = std::env::var_os("ITERUM_BOOT").map_or_else(|| "/usr/share/iterum/boot".into(), std::path::PathBuf::from);
    image::open(folder.join("wordmark.png")).unwrap_or_else(|_| image::DynamicImage::new_rgba8(300, 60))
}

impl Preview {
    fn draw(&self, cx: &cairo::Context, w: i32, h: i32) {
        let look = self.look.borrow();
        let Some(look) = look.as_ref() else { return };
        let dense = self.area.scale_factor();
        let u = UNIT * f64::from(w) / 1920.0;
        if self.drawn.borrow().0 != w * dense {
            let all = pictures(look, &name(), u * f64::from(dense)).into_iter().filter_map(|(n, p)| Some((n, surface(&p)?))).collect();
            self.drawn.replace((w * dense, all));
        }
        let drawn = self.drawn.borrow();
        let color = |c: [u8; 3]| cx.set_source_rgb(f64::from(c[0]) / 255.0, f64::from(c[1]) / 255.0, f64::from(c[2]) / 255.0);
        color(look.background);
        let _ = cx.paint();
        let put = |name: &str, x: f64, y: f64, scale: (f64, f64), alpha: f64| {
            let Some(s) = drawn.1.get(name) else { return };
            let k = 1.0 / f64::from(dense);
            let _ = cx.save();
            cx.translate(x, y);
            cx.scale(scale.0 * k, scale.1 * k);
            let _ = cx.set_source_surface(s, -f64::from(s.width()) / 2.0, -f64::from(s.height()) / 2.0);
            let _ = cx.paint_with_alpha(alpha);
            let _ = cx.restore();
        };
        let (left, top) = (f64::from(w) / 2.0 - 32.0 * u, f64::from(h) * 0.42 - 32.0 * u);
        let t = if look.motion && !self.asks.get() { self.now.get() * look.speed } else { iterum_pictures::boot::INTRO };
        for p in frame(t) {
            put(&p.name, left + p.x * u, top + p.y * u, p.scale, p.alpha);
        }
        if self.asks.get() {
            let word = drawn.1.get("word").map_or(0.0, |s| f64::from(s.height()) / f64::from(dense));
            let text = top + 78.0 * u + word + 14.0 * u;
            let middle = f64::from(w) / 2.0;
            put("field", middle, text + 22.0 * u, (1.0, 1.0), 1.0);
            for i in 0..6 {
                put("bullet", middle + (f64::from(i) - 2.5) * 7.0 * u, text + 22.0 * u, (1.0, 1.0), 1.0);
            }
            color(look.foreground);
            let l = self.area.create_pango_layout(Some(&tr("Enter the password for your disk")));
            let mut font = gtk::pango::FontDescription::from_string("Sans");
            font.set_absolute_size(7.0 * u * f64::from(gtk::pango::SCALE));
            l.set_font_description(Some(&font));
            cx.move_to(middle - f64::from(l.pixel_size().0) / 2.0, text);
            pangocairo::functions::show_layout(cx, &l);
        }
    }
}

pub fn page(live: &Live) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let area = gtk::DrawingArea::builder().hexpand(true).content_height(280).overflow(gtk::Overflow::Hidden).build();
    area.add_css_class("card");
    area.set_accessible_role(gtk::AccessibleRole::Img);
    area.update_property(&[Property::Label(&tr("How it looks while the PC starts"))]);
    // As a screen is: 16 to 9, whatever the window is.
    let frame = gtk::AspectFrame::builder().ratio(16.0 / 9.0).obey_child(false).child(&area).build();
    b.append(&frame);
    let p = Rc::new(Preview {
        area: area.clone(),
        look: RefCell::default(),
        drawn: RefCell::default(),
        began: Cell::new(0),
        now: Cell::new(0.0),
        asks: Cell::new(false),
    });
    let q = p.clone();
    area.set_draw_func(move |_, cx, w, h| q.draw(cx, w, h));
    let q = Rc::downgrade(&p);
    area.add_tick_callback(move |a, clock| {
        let Some(p) = q.upgrade() else { return glib::ControlFlow::Break };
        let now = clock.frame_time();
        if p.began.get() == 0 {
            p.began.set(now);
        }
        // Nothing is drawn for a picture that stands still.
        if p.look.borrow().as_ref().is_some_and(|l| l.motion) && !p.asks.get() {
            p.now.set((now - p.began.get()) as f64 / 1e6);
            a.queue_draw();
        }
        glib::ControlFlow::Continue
    });

    let says = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    says.add_css_class("bad");
    b.append(&says);

    let password = gtk::ToggleButton::builder().label(tr("With password")).valign(gtk::Align::Center).build();
    let again = gtk::Button::builder().label(tr("Play again")).valign(gtk::Align::Center).build();
    let show = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    show.append(&password);
    show.append(&again);
    let put = gtk::Button::builder().label(tr("Use it")).valign(gtk::Align::Center).build();
    put.add_css_class("suggested-action");
    b.append(&card([
        fact(&tr("Preview"), &tr("As it will be when the PC starts"), &show),
        fact(
            &tr("On the start screen"),
            &tr("Takes some seconds and an administrator's password. If it ever fails, the usual one comes back."),
            &put,
        ),
    ]));
    let q = p.clone();
    password.connect_toggled(move |t| {
        q.asks.set(t.is_active());
        q.began.set(0);
        q.area.queue_draw();
    });
    let (q, t) = (p.clone(), password.clone());
    again.connect_clicked(move |_| {
        t.set_active(false);
        q.began.set(0);
    });

    let refresh = {
        let (live, p, put, says) = (live.clone(), p.clone(), put.downgrade(), says.downgrade());
        move || {
            let (Some(put), Some(says)) = (put.upgrade(), says.upgrade()) else { return };
            let set: BootAnimation = live.get();
            let look = Look::new(&set);
            says.set_visible(look.is_err());
            if let Err(e) = &look {
                says.set_label(&tr(e));
            }
            let there = splash::is_in_place(&Root::to_read(), &set);
            put.set_sensitive(look.is_ok() && !there);
            put.set_label(&if there { tr("In use") } else { tr("Use it") });
            // What can't be used isn't shown either. The last good one stays.
            if let Ok(l) = look {
                p.look.replace(Some(l));
                p.drawn.replace((0, HashMap::new()));
                p.began.set(0);
                p.area.queue_draw();
            }
        }
    };
    refresh();
    let r = Rc::new(refresh);
    let (again, l) = (r.clone(), live.clone());
    put.connect_clicked(move |put| {
        put.set_sensitive(false);
        put.set_label(&tr("Working…"));
        let mut line = vec!["/usr/bin/iter".to_string(), "boot-animation".into(), "set".into()];
        line.extend(splash::words(&l.get()));
        let (window, again) = (put.root().and_downcast::<gtk::Window>(), again.clone());
        glib::spawn_future_local(async move {
            let out =
                gio::spawn_blocking(move || std::process::Command::new("pkexec").args(line).stdin(std::process::Stdio::null()).output())
                    .await;
            let failed = match out {
                // 126: the question for the password was closed.
                Ok(Ok(o)) if matches!(o.status.code(), Some(0 | 126)) => None,
                Ok(Ok(o)) => Some(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("").to_string()),
                Ok(Err(e)) => Some(e.to_string()),
                Err(_) => Some(String::new()),
            };
            if let Some(e) = failed {
                gtk::AlertDialog::builder()
                    .modal(true)
                    .message(tr("This couldn't be changed"))
                    .detail(tr(&e))
                    .build()
                    .show(window.as_ref());
            }
            again();
        });
    });
    let keep = RefCell::new(Some(live.on_change(move |c| {
        if c.contains(&"boot-animation") {
            r();
        }
    })));
    b.connect_unrealize(move |_| drop(keep.take()));
    b.upcast()
}
