// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel of "Look inside" (SPEC sections 5.11 and 5.12): what something is called, why it looks as it does, and dials
//! to change it. Everything ends up in the user's CSS, where it can be read, changed and taken back.
//!
//! The pointing itself is in `iterum_ui::inside`, in every program.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_css::edit;
use iterum_ui::inside::{self, Piece, Seen};
use iterum_ui::{tr, tr_later};

use crate::{panel, shell};

thread_local! {
    static OPEN: RefCell<Option<Rc<Inside>>> = const { RefCell::new(None) };
    /// The style that was copied, to put on something else.
    static COPIED: RefCell<Vec<(String, String)>> = const { RefCell::new(vec![]) };
}

/// Writes one property, or takes it out.
type Put = Rc<dyn Fn(&str, Option<String>)>;

struct Inside {
    window: gtk::Window,
    page: gtk::Box,
    seen: RefCell<Seen>,
    /// Which of them is shown, and for which of its names changes are.
    chosen: Cell<usize>,
    only: Cell<bool>,
    left: Cell<bool>,
    _watch: Option<gio::FileMonitor>,
}

pub fn toggle() {
    if let Some(i) = OPEN.take() {
        i.close();
        return;
    }
    let _ = std::fs::remove_file(inside::seen());
    if let Err(e) = std::fs::write(inside::switch(), "") {
        eprintln!("Pointing can't be switched on: {e}");
        return;
    }
    let s = shell();
    let window = panel::surface(&s.app, "inside", Layer::Overlay);
    window.set_monitor(panel::monitor(&s.desk.active_screen()).as_ref());
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, 60);
    window.set_margin(Edge::Left, 16);
    window.set_margin(Edge::Right, 16);
    // Esc has to work wherever one pointed last.
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.update_property(&[Property::Label(&tr("Look inside"))]);
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).width_request(340).build();
    page.add_css_class("sheet");
    window.set_child(Some(&page));
    let watch = gio::File::for_path(inside::seen()).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok();
    let off = gio::File::for_path(inside::switch()).monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE).ok();
    let me = Rc::new(Inside {
        window,
        page,
        seen: RefCell::default(),
        chosen: Cell::new(0),
        only: Cell::new(false),
        left: Cell::new(false),
        _watch: watch.clone(),
    });
    me.side();
    if let Some(w) = watch {
        let weak = Rc::downgrade(&me);
        w.connect_changed(move |_, _, _, _| {
            if let Some(me) = weak.upgrade() {
                me.read();
            }
        });
    }
    // Esc in any window switches it off.
    if let Some(o) = off {
        o.connect_changed(|_, _, _, _| {
            if !inside::switch().exists()
                && let Some(i) = OPEN.take()
            {
                i.close();
            }
        });
        std::mem::forget(o);
    }
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, k, _, _| {
        if k == gdk::Key::Escape {
            if let Some(i) = OPEN.take() {
                i.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    me.window.add_controller(keys);
    me.fill();
    me.window.present();
    OPEN.set(Some(me));
}

fn file() -> PathBuf {
    shell().live.with(|c| c.paths().user.join("style.css"))
}

fn text() -> String {
    std::fs::read_to_string(file()).unwrap_or_default()
}

/// Changes the file, or says why not.
fn change(title: &str, f: impl Fn(&str) -> String) -> Result<(), String> {
    let before = text();
    let after = f(&before);
    // Asked for before, because the settings can't be read while they change.
    let file = file();
    shell().live.change(|c| c.write_css(title, &file, &after)).map_err(|e| e.to_string())
}

/// The controls for one property: its words, its name, the unit, and how far it goes.
const DIALS: [(&str, &str, &str, f64); 7] = [
    (tr_later("Corners"), "border-radius", "px", 40.0),
    (tr_later("Space inside"), "padding", "px", 40.0),
    (tr_later("Space around"), "margin", "px", 40.0),
    (tr_later("Border"), "border-width", "px", 12.0),
    (tr_later("Text size"), "font-size", "px", 48.0),
    (tr_later("Least width"), "min-width", "px", 600.0),
    (tr_later("Least height"), "min-height", "px", 300.0),
];

fn words(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).build();
    for c in classes {
        l.add_css_class(c);
    }
    l
}

fn line(name: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    b.append(&gtk::Label::builder().label(name).xalign(0.0).hexpand(true).build());
    control.as_ref().update_property(&[Property::Label(name)]);
    b.append(control);
    b
}

impl Inside {
    fn close(&self) {
        let _ = std::fs::remove_file(inside::switch());
        let _ = std::fs::remove_file(inside::seen());
        self.window.destroy();
    }

    fn side(&self) {
        self.window.set_anchor(Edge::Right, !self.left.get());
        self.window.set_anchor(Edge::Left, self.left.get());
    }

    fn read(self: &Rc<Self>) {
        let Some(s) = std::fs::read(inside::seen()).ok().and_then(|t| serde_json::from_slice::<Seen>(&t).ok()) else { return };
        if s != *self.seen.borrow() && !s.pieces.is_empty() {
            self.seen.replace(s);
            self.chosen.set(0);
            self.only.set(false);
            self.fill();
        }
    }

    /// The name changes are made for.
    fn selector(&self, p: &Piece) -> String {
        if self.only.get() && !p.only.is_empty() { p.only.clone() } else { p.selector.clone() }
    }

    fn piece(&self) -> Option<Piece> {
        self.seen.borrow().pieces.get(self.chosen.get()).cloned()
    }

    fn head(self: &Rc<Self>) -> gtk::Box {
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let t = words(&tr("Look inside"), &["title"]);
        t.set_hexpand(true);
        top.append(&t);
        let other = gtk::Button::builder().icon_name("object-flip-horizontal-symbolic").tooltip_text(tr("To the other side")).build();
        other.update_property(&[Property::Label(&tr("To the other side"))]);
        let weak = Rc::downgrade(self);
        other.connect_clicked(move |_| {
            if let Some(me) = weak.upgrade() {
                me.left.set(!me.left.get());
                me.side();
            }
        });
        let shut = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(tr("Close")).build();
        shut.update_property(&[Property::Label(&tr("Close"))]);
        shut.connect_clicked(|_| toggle());
        for b in [&other, &shut] {
            b.add_css_class("flat");
            top.append(b);
        }
        top
    }

    fn fill(self: &Rc<Self>) {
        while let Some(c) = self.page.first_child() {
            self.page.remove(&c);
        }
        self.page.append(&self.head());
        let Some(p) = self.piece() else {
            self.page.append(&words(&tr("Point at anything and click on it. Esc ends it."), &["muted"]));
            self.page.append(&self.frames());
            self.page.append(&self.hidden());
            return;
        };
        let sel = self.selector(&p);
        let now = text();

        // Where it is: from the whole to the piece.
        let path = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(8)
            .row_spacing(2)
            .column_spacing(2)
            .build();
        let n = self.seen.borrow().pieces.len();
        for i in (0..n).rev() {
            let name = self.seen.borrow().pieces[i].selector.rsplit(' ').next().unwrap_or_default().to_string();
            let b = gtk::ToggleButton::builder().label(&name).active(i == self.chosen.get()).build();
            b.add_css_class("flat");
            b.add_css_class("small");
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(me) = weak.upgrade() {
                    me.chosen.set(i);
                    me.fill();
                }
            });
            path.insert(&b, -1);
        }
        self.page.append(&path);
        if !p.help.is_empty() {
            self.page.append(&words(&tr(&p.help), &[]));
        }
        let name = words(&sel, &["mono", "small"]);
        name.set_selectable(true);
        self.page.append(&name);
        self.page.append(&words(&format!("{} × {} px   {}   {}", p.size.0, p.size.1, p.color, p.font), &["muted", "small"]));
        if !p.only.is_empty() && p.only != p.selector {
            let seg = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            seg.add_css_class("seg");
            let all = gtk::ToggleButton::builder().label(tr("All like it")).active(!self.only.get()).hexpand(true).build();
            let one = gtk::ToggleButton::builder().label(tr("Only this one")).active(self.only.get()).group(&all).hexpand(true).build();
            for (b, only) in [(&all, false), (&one, true)] {
                let weak = Rc::downgrade(self);
                b.connect_toggled(move |b| {
                    if let Some(me) = weak.upgrade().filter(|m| b.is_active() && m.only.get() != only) {
                        me.only.set(only);
                        me.fill();
                    }
                });
                seg.append(b);
            }
            self.page.append(&seg);
        }

        let wrong = words("", &["bad"]);
        wrong.set_visible(false);
        let put: Put = {
            let (sel, wrong) = (sel.clone(), wrong.clone());
            Rc::new(move |property, value| {
                let r = change("Look inside", |t| edit::set(t, &sel, property, value.as_deref()));
                wrong.set_label(r.as_ref().err().map_or("", String::as_str));
                wrong.set_visible(r.is_err());
            })
        };
        let dials = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let own = gtk::Entry::builder().placeholder_text("transform: scale(1.1)").build();
        let p2 = put.clone();
        own.connect_activate(move |e| {
            let t = e.text();
            if let Some((n, v)) = t.trim_end_matches(';').split_once(':') {
                p2(n.trim(), Some(v.trim().into()));
                e.set_text("");
            }
        });
        dials.append(&line(&tr("Any line of CSS"), &own));
        for (title, property) in [(tr("Background"), "background"), (tr("Text colour"), "color")] {
            let b = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(true).build()));
            let have =
                edit::get(&now, &sel, property).unwrap_or_else(|| if property == "color" { p.color.clone() } else { "transparent".into() });
            if let Some(c) = iterum_css::value::color(&have).and_then(|c| gdk::RGBA::parse(&c).ok()) {
                b.set_rgba(&c);
            }
            let put = put.clone();
            b.connect_rgba_notify(move |b| {
                let c = b.rgba();
                let v = |x: f32| (x * 255.0).round() as u8;
                let hex = format!("#{:02X}{:02X}{:02X}{:02X}", v(c.red()), v(c.green()), v(c.blue()), v(c.alpha()));
                put(property, Some(hex.strip_suffix("FF").filter(|h| h.len() == 7).map_or_else(|| hex.clone(), Into::into)));
            });
            dials.append(&line(&title, &b));
        }
        for (title, property, unit, most) in DIALS {
            let have = edit::get(&now, &sel, property).and_then(|v| iterum_css::value::length(v.split(' ').next()?));
            let s = gtk::SpinButton::with_range(0.0, most, 1.0);
            s.set_value(have.unwrap_or(0.0));
            s.set_width_chars(5);
            let put = put.clone();
            s.connect_value_changed(move |s| put(property, Some(format!("{}{unit}", s.value()))));
            dials.append(&line(&tr(title), &s));
        }
        let clear = gtk::SpinButton::with_range(0.0, 100.0, 5.0);
        clear.set_value(edit::get(&now, &sel, "opacity").and_then(|v| iterum_css::value::share(&v)).unwrap_or(1.0) * 100.0);
        let p2 = put.clone();
        clear.connect_value_changed(move |s| p2("opacity", Some(format!("{}%", s.value()))));
        dials.append(&line(&tr("Opacity"), &clear));
        if let Some(t) = &p.text {
            let e = gtk::Entry::builder()
                .text(edit::get(&now, &sel, "content").map_or_else(|| t.clone(), |c| c.trim_matches('"').into()))
                .build();
            let p2 = put.clone();
            e.connect_activate(move |e| p2("content", Some(format!("\"{}\"", e.text().replace(['"', '\n', '\\'], "'")))));
            dials.append(&line(&tr("Words"), &e));
        }
        let gone =
            gtk::Switch::builder().active(edit::get(&now, &sel, "display").as_deref() == Some("none")).valign(gtk::Align::Center).build();
        let p2 = put.clone();
        gone.connect_active_notify(move |g| p2("display", g.is_active().then(|| "none".into())));
        dials.append(&line(&tr("Hide it"), &gone));
        self.page.append(
            &gtk::ScrolledWindow::builder()
                .child(&dials)
                .propagate_natural_height(true)
                .max_content_height(300)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        );
        self.page.append(&wrong);

        if !p.said.is_empty() {
            self.page.append(&words(&tr("Why it looks like this"), &["heading"]));
            for s in p.said.iter().take(8) {
                let at = format!("{}:{}", s.file.file_name().unwrap_or_default().to_string_lossy(), s.line);
                let l = words(&format!("{}: {}   {at}", s.name, s.value), &["mono", "small"]);
                if !s.counts {
                    l.add_css_class("muted");
                    let a = pango::AttrList::new();
                    a.insert(pango::AttrInt::new_strikethrough(true));
                    l.set_attributes(Some(&a));
                    l.set_tooltip_text(Some(&tr("Something stronger says otherwise")));
                }
                self.page.append(&l);
            }
        }
        self.page.append(&self.buttons(&p, &sel));
    }

    fn buttons(self: &Rc<Self>, p: &Piece, sel: &str) -> gtk::FlowBox {
        let all = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(3)
            .row_spacing(4)
            .column_spacing(4)
            .build();
        let add = |name: &str, f: Box<dyn Fn()>| {
            let b = gtk::Button::with_label(name);
            b.connect_clicked(move |_| f());
            all.insert(&b, -1);
        };
        let weak = Rc::downgrade(self);
        let (s, w) = (sel.to_string(), weak.clone());
        add(
            &tr("Back to the theme"),
            Box::new(move || {
                let _ = change("Back to the theme", |t| edit::clear(t, &s));
                if let Some(me) = w.upgrade() {
                    me.fill();
                }
            }),
        );
        let s = sel.to_string();
        add(&tr("Copy style"), Box::new(move || COPIED.set(edit::all(&text(), &s))));
        let (s, w) = (sel.to_string(), weak);
        add(
            &tr("Paste style"),
            Box::new(move || {
                let style = COPIED.with_borrow(Clone::clone);
                // What it says and whether it is there belongs to the piece, and not to its style.
                let look = || style.iter().filter(|(n, _)| !matches!(n.as_str(), "content" | "display" | "order") && !n.starts_with("--"));
                let _ = change("Paste style", |t| look().fold(t.to_string(), |t, (n, v)| edit::set(&t, &s, n, Some(v))));
                if let Some(me) = w.upgrade() {
                    me.fill();
                }
            }),
        );
        if !p.settings.is_empty() {
            let part = p.settings.clone();
            add(
                &tr("Its settings"),
                Box::new(move || {
                    // All keys go to this panel, so it makes room for the other window.
                    toggle();
                    shell().open_settings(&part);
                }),
            );
        }
        add(
            &tr("Edit the CSS"),
            Box::new(|| {
                toggle();
                shell().open_settings("css");
            }),
        );
        all
    }

    /// The compositor draws the frame of a window, so nobody can point at it. It is chosen by its program.
    fn frames(self: &Rc<Self>) -> gtk::Box {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let s = shell();
        let mut names: Vec<(String, String)> = vec![("window".into(), tr("The frame of all windows"))];
        for w in &s.desk.state().windows {
            let short = w.app.rsplit('.').next().unwrap_or(&w.app).to_lowercase().replace(|c: char| !c.is_alphanumeric(), "-");
            let sel = format!("window.{short}");
            if !short.is_empty() && !names.iter().any(|(n, _)| *n == sel) {
                names.push((sel, format!("{}: {}", tr("The frame of"), s.apps.name(&w.app))));
            }
        }
        for (sel, name) in names {
            let c = gtk::Button::builder().child(&words(&name, &[])).build();
            c.add_css_class("flat");
            c.update_property(&[Property::Label(&name)]);
            let weak = Rc::downgrade(self);
            c.connect_clicked(move |_| {
                let Some(me) = weak.upgrade() else { return };
                me.seen.replace(Seen {
                    app: String::new(),
                    pieces: vec![Piece {
                        selector: sel.clone(),
                        help: name.clone(),
                        settings: "windows".into(),
                        color: "#000000".into(),
                        ..Piece::default()
                    }],
                });
                me.chosen.set(0);
                me.fill();
            });
            b.append(&c);
        }
        b
    }

    /// What was hidden, because one can't click on what isn't there.
    fn hidden(self: &Rc<Self>) -> gtk::Box {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let all = edit::hidden(&text());
        if all.is_empty() {
            return b;
        }
        b.append(&words(&tr("Hidden"), &["heading"]));
        for sel in all {
            let show = gtk::Button::with_label(&tr("Show it again"));
            let l = line(&sel, &show);
            show.update_property(&[Property::Label(&format!("{}: {sel}", tr("Show it again")))]);
            let weak = Rc::downgrade(self);
            show.connect_clicked(move |_| {
                let _ = change("Show it again", |t| edit::set(t, &sel, "display", None));
                if let Some(me) = weak.upgrade() {
                    me.fill();
                }
            });
            b.append(&l);
        }
        b
    }
}
