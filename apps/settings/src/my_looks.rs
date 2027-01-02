// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks with a name, kept by the user, and six looks made from the wallpaper (SPEC section 5.11).

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, glib, pango, prelude::*};
use iterum_config::Change;
use iterum_ipc::{Client, Reply, Request, Target};
use iterum_ui::{Live, mini, theme, tr, try_on};

/// The picture of a look is this large at most.
const PICTURE: (u32, u32) = (480, 300);

pub fn page(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 10);
    all.add_css_class("card");
    all.add_css_class("looks");

    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
    for (t, class) in [(tr("My looks"), "what"), (tr("Keeps how everything looks now, to come back to it with one click"), "help")] {
        let l = gtk::Label::builder().label(t).xalign(0.0).wrap(true).build();
        l.add_css_class(class);
        words.append(&l);
    }
    if let Some(l) = words.last_child() {
        l.add_css_class("muted");
    }

    let name = gtk::Entry::builder().placeholder_text(tr("Name")).width_chars(12).valign(gtk::Align::Center).build();
    name.update_property(&[Property::Label(&tr("Name of the look"))]);
    let keep = gtk::Button::builder().label(tr("Keep this look")).valign(gtk::Align::Center).sensitive(false).build();
    let both = iterum_ui::fold::beside(&name, &keep, 8, 110);
    // With little room the field stands below the words.
    all.append(&iterum_ui::fold::beside(&words, &both, 16, 210));
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .column_spacing(10)
        .row_spacing(10)
        .min_children_per_line(2)
        .max_children_per_line(4)
        .build();
    flow.update_property(&[Property::Label(&tr("My looks"))]);
    all.append(&flow);
    let wrong = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    wrong.add_css_class("bad");
    wrong.set_accessible_role(gtk::AccessibleRole::Alert);
    all.append(&wrong);

    let say = Rc::new(move |e: Option<String>| {
        wrong.set_label(e.as_deref().unwrap_or_default());
        wrong.set_visible(e.is_some());
    });
    let fill: Rc<dyn Fn()> = {
        let (live, flow, say) = (live.clone(), flow.clone(), say.clone());
        Rc::new(move || {
            while let Some(c) = flow.first_child() {
                flow.remove(&c);
            }
            for (name, picture) in live.with(iterum_config::Config::looks) {
                flow.insert(&one(&live, &name, picture, say.clone(), flow.downgrade()), -1);
            }
            flow.set_visible(flow.first_child().is_some());
        })
    };
    fill();
    let k = keep.clone();
    name.connect_changed(move |n| k.set_sensitive(!n.text().trim().is_empty()));
    let k = keep.clone();
    name.connect_activate(move |_| k.emit_clicked());
    let live = live.clone();
    keep.connect_clicked(move |_| {
        let wanted = name.text().trim().to_string();
        match live.with(|c| c.keep_look(&wanted)) {
            Ok(file) => {
                say(None);
                name.set_text("");
                photograph(&file);
                fill();
            }
            Err(e) => say(Some(e.to_string())),
        }
    });
    all.upcast()
}

/// A small picture of the desktop as it is. Without one, the look still has its name.
pub fn photograph(file: &std::path::Path) {
    let Ok(mut c) = Client::connect() else { return };
    let Ok(Reply::State(s)) = c.ask(&Request::State) else { return };
    let Some(screen) = s.screens.iter().find(|s| s.focused).or(s.screens.first()) else { return };
    let raw = file.with_extension("raw");
    let ask = Request::Capture {
        target: Target::Screen(screen.name.clone()),
        max_width: PICTURE.0,
        max_height: PICTURE.1,
        path: raw.to_string_lossy().into_owned(),
    };
    if let (Ok(Reply::Picture { width, height }), Ok(data)) = (c.ask(&ask), std::fs::read(&raw))
        && data.len() >= (width * height * 4) as usize
    {
        let t = gdk::MemoryTexture::new(
            width as i32,
            height as i32,
            gdk::MemoryFormat::R8g8b8a8Premultiplied,
            &glib::Bytes::from_owned(data),
            width as usize * 4,
        );
        if let Err(e) = t.save_to_png(file) {
            eprintln!("The look has no picture: {e}");
        }
    }
    let _ = std::fs::remove_file(&raw);
}

fn one(
    live: &Live,
    name: &str,
    picture: Option<std::path::PathBuf>,
    say: Rc<impl Fn(Option<String>) + 'static>,
    flow: glib::WeakRef<gtk::FlowBox>,
) -> gtk::Widget {
    let over = gtk::Overlay::new();
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let p = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).height_request(84).width_request(120).build();
    p.add_css_class("paper");
    if let Some(t) = picture.and_then(|f| gdk::Texture::from_filename(f).ok()) {
        p.set_paintable(Some(&t));
    }
    column.append(&p);
    column.append(&gtk::Label::builder().label(name).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
    let b = gtk::Button::builder().child(&column).build();
    b.add_css_class("flat");
    b.add_css_class("paper-choice");
    b.update_property(&[Property::Label(&format!("{}: {name}", tr("Use the look")))]);
    let (l, n) = (live.clone(), name.to_string());
    try_on::on(live, &b, move || l.with(|c| c.look_changes(&n)).unwrap_or_default());
    let (l, n, s) = (live.clone(), name.to_string(), say.clone());
    b.connect_clicked(move |_| {
        l.end_preview();
        s(l.change(|c| c.use_look(&n)).err().map(|e| e.to_string()));
    });
    over.set_child(Some(&b));
    let away = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(8)
        .margin_end(8)
        .build();
    away.add_css_class("osd");
    away.update_property(&[Property::Label(&format!("{}: {name}", tr("Forget the look")))]);
    away.set_tooltip_text(Some(&tr("Forget the look")));
    let (l, n, o) = (live.clone(), name.to_string(), over.downgrade());
    away.connect_clicked(move |_| match l.with(|c| c.forget_look(&n)) {
        Ok(()) => {
            if let (Some(f), Some(c)) = (flow.upgrade(), o.upgrade().and_then(|o| o.parent())) {
                f.remove(&c);
                f.set_visible(f.first_child().is_some());
            }
        }
        Err(e) => say(Some(e.to_string())),
    });
    over.add_overlay(&away);
    over.upcast()
}

/// Six finished looks from the colours of the wallpaper.
pub fn six(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
    all.add_css_class("card");
    all.add_css_class("looks");
    for (t, class) in [(tr("Six looks from this picture"), "what"), (tr("Point at one to see it, and click to keep it"), "help")] {
        let l = gtk::Label::builder().label(t).xalign(0.0).wrap(true).build();
        l.add_css_class(class);
        all.append(&l);
    }
    if let Some(l) = all.last_child() {
        l.add_css_class("muted");
    }
    let row = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(3)
        .max_children_per_line(6)
        .build();
    all.append(&row);
    let fill = {
        let (live, row) = (live.clone(), row.downgrade());
        move || {
            let Some(row) = row.upgrade() else { return };
            while let Some(c) = row.first_child() {
                row.remove(&c);
            }
            let colors = theme::look(&live).palette;
            for (name, dots, changes) in iterum_components::palette::six(&colors) {
                let line = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
                let both = gtk::Box::builder().halign(gtk::Align::Center).spacing(2).build();
                for d in &dots {
                    both.append(&mini::dot(&live, d));
                }
                line.append(&both);
                let words = tr(name);
                line.append(&gtk::Label::new(Some(&words)));
                let b = gtk::Button::builder().child(&line).build();
                b.add_css_class("flat");
                b.update_property(&[Property::Label(&words)]);
                let changes: Vec<Change> = changes.into_iter().map(|(c, k, v)| try_on::change(c, k, v)).collect();
                let c = changes.clone();
                try_on::on(&live, &b, move || c.clone());
                let live = live.clone();
                b.connect_clicked(move |_| {
                    live.end_preview();
                    if let Err(e) = live.apply("A look from the picture", &changes) {
                        eprintln!("{e}");
                    }
                });
                row.insert(&b, -1);
            }
        }
    };
    fill();
    let picture = std::cell::RefCell::new(live.value("wallpaper", "picture"));
    let l = live.clone();
    live.follow(&all, move |c| {
        // Another picture has other looks. What is only tried out doesn't count.
        if c.contains(&"wallpaper") && !l.with(iterum_config::Config::is_preview) {
            let now = l.value("wallpaper", "picture");
            if picture.replace(now.clone()) != now {
                fill();
            }
        }
    });
    all.upcast()
}
