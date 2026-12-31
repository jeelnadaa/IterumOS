// SPDX-License-Identifier: GPL-3.0-or-later
//! Screenshots: the whole screen, a window, or an area.
//!
//! For an area the screen is frozen first, so menus and videos can be captured.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::Screenshots;
use iterum_ipc::Target;
use iterum_ui::tr;

use crate::{panel, shell};

pub fn take(what: &str, window: Option<u64>) {
    let s = shell();
    match what {
        "window" => {
            let id = window.or(s.desk.state().focused);
            if let Some(t) = id.and_then(|id| s.desk.picture(Target::Window(id), 0, 0)) {
                keep(&t);
            }
        }
        "area" => area(false),
        "tools" => area(true),
        _ => {
            if let Some(t) = s.desk.picture(Target::Screen(s.desk.active_screen()), 0, 0) {
                keep(&t);
            }
        }
    }
}

fn folder(set: &Screenshots) -> PathBuf {
    match set.folder.strip_prefix("~/") {
        // "Pictures" has another name in other languages.
        Some(r) => match r.strip_prefix("Pictures") {
            Some(rest) => glib::user_special_dir(glib::UserDirectory::Pictures)
                .unwrap_or_else(|| glib::home_dir().join("Pictures"))
                .join(rest.trim_start_matches('/')),
            None => glib::home_dir().join(r),
        },
        None => PathBuf::from(&set.folder),
    }
}

/// Copies and saves a picture, as the settings say.
fn keep(t: &gdk::Texture) {
    let s = shell();
    let set: Screenshots = s.live.get();
    if set.copy {
        crate::clip::copy_picture(t);
    }
    let mut saved = None;
    if set.save {
        let folder = folder(&set);
        let _ = std::fs::create_dir_all(&folder);
        let name =
            glib::DateTime::now_local().and_then(|n| n.format(&set.name)).map_or_else(|_| "Screenshot".into(), |n| n.replace('/', "-"));
        // Two in one second get a number each.
        let path =
            (0..100).map(|i| folder.join(if i == 0 { format!("{name}.png") } else { format!("{name} ({i}).png") })).find(|p| !p.exists());
        if let Some(p) = path {
            match t.save_to_png(&p) {
                Ok(()) => saved = Some(p),
                Err(e) => eprintln!("The screenshot can't be saved: {e}"),
            }
        }
    }
    let words = match (&saved, set.copy) {
        (Some(p), true) => {
            format!("{} {}", tr("Copied, and saved as"), p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        }
        (Some(p), false) => format!("{} {}", tr("Saved as"), p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
        (None, true) => tr("Copied"),
        (None, false) => return,
    };
    let mut c = std::process::Command::new("notify-send");
    c.args(["-a", &tr("Screenshot"), "-i"]);
    c.arg(saved.as_ref().map_or_else(|| "applets-screenshooter".into(), |p| p.to_string_lossy().into_owned()));
    c.args(["-h", "boolean:transient:true", &tr("Screenshot taken"), &words]);
    crate::apps::spawn(c);
}

#[derive(Clone, Copy, Default)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Lets the user draw a rectangle on a frozen picture of the screen.
fn area(tools: bool) {
    let s = shell();
    let name = s.desk.active_screen();
    let Some(screen) = s.desk.state().screens.iter().find(|x| x.name == name).cloned() else { return };
    let Some(frozen) = s.desk.picture(Target::Screen(name.clone()), 0, 0) else { return };
    let w = panel::surface(&s.app, "shot", Layer::Overlay);
    w.add_css_class("shot-screen");
    w.set_monitor(panel::monitor(&name).as_ref());
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        w.set_anchor(e, true);
    }
    panel::stretch(&w);
    w.set_exclusive_zone(-1);
    w.set_keyboard_mode(KeyboardMode::Exclusive);
    w.set_cursor_from_name(Some("crosshair"));
    w.update_property(&[Property::Label(&tr("Drag over the area to capture. Esc cancels."))]);
    let picture = gtk::Picture::builder().paintable(&frozen).content_fit(gtk::ContentFit::Fill).can_shrink(true).build();
    let draw = gtk::DrawingArea::new();
    let over = gtk::Overlay::builder().child(&picture).build();
    over.add_overlay(&draw);
    let chosen: Rc<Cell<Option<Area>>> = Rc::default();
    let windows: Vec<Area> = s
        .desk
        .state()
        .windows
        .iter()
        .rev()
        .filter(|x| x.visible && x.screen == name)
        .map(|x| Area { x: f64::from(x.x - screen.x), y: f64::from(x.y - screen.y), w: f64::from(x.width), h: f64::from(x.height) })
        .collect();
    let c = chosen.clone();
    draw.set_draw_func(move |_, cx, w, h| {
        cx.set_source_rgba(0.0, 0.0, 0.0, 0.42);
        cx.rectangle(0.0, 0.0, f64::from(w), f64::from(h));
        if let Some(a) = c.get() {
            // A hole where the picture will be taken.
            cx.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
            cx.rectangle(a.x, a.y, a.w, a.h);
        }
        let _ = cx.fill();
        if let Some(a) = c.get() {
            cx.set_source_rgb(0.95, 0.69, 0.12);
            cx.set_line_width(2.0);
            cx.rectangle(a.x, a.y, a.w, a.h);
            let _ = cx.stroke();
        }
    });
    w.set_child(Some(&over));

    // A video instead of a picture, and what is heard in it.
    let video: Rc<Cell<bool>> = Rc::default();
    let sound: Rc<Cell<iterum_system::record::Sound>> = Rc::default();
    let finish = {
        let (w, frozen, chosen) = (w.clone(), frozen.clone(), chosen.clone());
        let (video, sound) = (video.clone(), sound.clone());
        Rc::new(move |whole: bool| {
            w.destroy();
            if video.get() {
                let area = chosen.get().filter(|a| !whole && a.w >= 8.0 && a.h >= 8.0);
                let area = area.map(|a| (screen.x + a.x as i32, screen.y + a.y as i32, a.w as i32, a.h as i32));
                let wish = iterum_system::record::Wish { screen: screen.name.clone(), area, sound: sound.get(), ..Default::default() };
                // The dimmed screen has to be gone first.
                glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || crate::record::start(&wish));
                return;
            }
            let k = f64::from(frozen.width()) / f64::from(screen.width.max(1));
            let a =
                if whole { Some(Area { x: 0.0, y: 0.0, w: f64::from(screen.width), h: f64::from(screen.height) }) } else { chosen.get() };
            if let Some(t) = a.filter(|a| a.w >= 2.0 && a.h >= 2.0).and_then(|a| cut(&frozen, a, k)) {
                keep(&t);
            }
        })
    };
    let drag = gtk::GestureDrag::new();
    let (c, d) = (chosen.clone(), draw.clone());
    let start: Rc<Cell<(f64, f64)>> = Rc::default();
    let moved: Rc<Cell<bool>> = Rc::default();
    let (st, mv) = (start.clone(), moved.clone());
    drag.connect_drag_begin(move |_, x, y| {
        st.set((x, y));
        mv.set(false);
    });
    let (st, mv) = (start.clone(), moved.clone());
    drag.connect_drag_update(move |_, dx, dy| {
        if dx.abs() + dy.abs() < 5.0 {
            return;
        }
        mv.set(true);
        let (x, y) = st.get();
        c.set(Some(Area { x: x.min(x + dx).max(0.0), y: y.min(y + dy).max(0.0), w: dx.abs(), h: dy.abs() }));
        d.queue_draw();
    });
    let (f, c) = (finish.clone(), chosen.clone());
    drag.connect_drag_end(move |_, _, _| {
        // A plain click takes the window under the pointer, which is marked already.
        if moved.get() || c.get().is_some() {
            f(false);
        }
    });
    draw.add_controller(drag);
    let motion = gtk::EventControllerMotion::new();
    let (c, d) = (chosen.clone(), draw.clone());
    motion.connect_motion(move |m, x, y| {
        if m.current_event_state().contains(gdk::ModifierType::BUTTON1_MASK) {
            return;
        }
        c.set(windows.iter().find(|a| x >= a.x && y >= a.y && x < a.x + a.w && y < a.y + a.h).copied());
        d.queue_draw();
    });
    draw.add_controller(motion);
    let keys = gtk::EventControllerKey::new();
    let (win, f) = (w.clone(), finish.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        match key {
            gdk::Key::Escape => win.destroy(),
            gdk::Key::Return | gdk::Key::KP_Enter => f(true),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    w.add_controller(keys);
    if tools {
        let bar = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).valign(gtk::Align::Start).margin_top(24).build();
        bar.add_css_class("sheet");
        bar.add_css_class("shot-bar");
        let words = gtk::Label::new(Some(&tr("Drag over an area, or click a window")));
        let kinds = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        kinds.add_css_class("linked");
        let picture = gtk::ToggleButton::builder().label(tr("Picture")).active(true).build();
        let film = gtk::ToggleButton::builder().label(tr("Video")).group(&picture).build();
        kinds.append(&picture);
        kinds.append(&film);
        bar.append(&kinds);
        let heard = gtk::Box::builder().spacing(6).visible(false).build();
        for (name, system) in [(tr("Sound"), true), (tr("Microphone"), false)] {
            let c = gtk::CheckButton::with_label(&name);
            let sound = sound.clone();
            c.connect_toggled(move |c| {
                let mut s = sound.get();
                if system {
                    s.system = c.is_active()
                } else {
                    s.microphone = c.is_active()
                }
                sound.set(s);
            });
            heard.append(&c);
        }
        bar.append(&heard);
        let v = video.clone();
        film.connect_toggled(move |b| {
            v.set(b.is_active());
            heard.set_visible(b.is_active());
        });
        bar.append(&words);
        let all = gtk::Button::with_label(&tr("Whole screen"));
        let f = finish.clone();
        all.connect_clicked(move |_| f(true));
        bar.append(&all);
        let cancel = gtk::Button::with_label(&tr("Cancel"));
        let win = w.clone();
        cancel.connect_clicked(move |_| win.destroy());
        bar.append(&cancel);
        over.add_overlay(&bar);
    }
    w.present();
}

/// A part of a picture, in its own pixels.
fn cut(t: &gdk::Texture, a: Area, k: f64) -> Option<gdk::Texture> {
    let (x, y) = (((a.x * k).round() as i32).clamp(0, t.width() - 1), ((a.y * k).round() as i32).clamp(0, t.height() - 1));
    let (w, h) = (((a.w * k).round() as i32).clamp(1, t.width() - x), ((a.h * k).round() as i32).clamp(1, t.height() - y));
    let mut d = gdk::TextureDownloader::new(t);
    d.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = d.download_bytes();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let from = row as usize * stride + x as usize * 4;
        out.extend_from_slice(bytes.get(from..from + w as usize * 4)?);
    }
    Some(gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(out), w as usize * 4).upcast())
}
