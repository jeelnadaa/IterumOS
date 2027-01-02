// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns any setting from the schema into a control. Nothing here knows about
//! a particular setting, so a new one appears in Settings by itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_config::Origin;
use iterum_schema::{ChoiceInfo, ComponentInfo, Gradient, Kind, Setting, TextKind, Value, keys, parse_color};

use crate::{Live, records, tr};

pub type Get = Rc<dyn Fn() -> Value>;
pub type Set = Rc<dyn Fn(Option<Value>)>;

/// A control and the way to show a value that changed elsewhere.
pub struct Editor {
    pub widget: gtk::Widget,
    pub refresh: Rc<dyn Fn()>,
    /// Goes under the title instead of beside it.
    pub wide: bool,
}

pub fn describe(widget: &impl IsA<gtk::Accessible>, s: &Setting) {
    widget.update_property(&[Property::Label(&tr(s.title)), Property::Description(&tr(s.help).replace('`', ""))]);
}

/// The help texts are also pages of the guide, where `this` is something to write down exactly. So it is here.
pub fn with_code(help: &str) -> String {
    let mut out = String::new();
    let parts: Vec<&str> = help.split('`').collect();
    for (i, t) in parts.iter().enumerate() {
        let t = gtk::glib::markup_escape_text(t);
        // One that is never closed is just a sign.
        match i % 2 {
            1 if i + 1 < parts.len() => out.push_str(&format!("<tt>{t}</tt>")),
            1 => out.push_str(&format!("`{t}")),
            _ => out.push_str(&t),
        }
    }
    out
}

/// Runs `f` with only the last value once changes pause for a moment, so
/// dragging a slider doesn't write a file for every pixel.
fn calm(f: impl Fn(Value) + 'static) -> impl Fn(Value) {
    let waiting: Rc<RefCell<Option<Value>>> = Rc::default();
    let f = Rc::new(f);
    move |v| {
        if waiting.borrow_mut().replace(v).is_none() {
            let (waiting, f) = (waiting.clone(), f.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
                let v = waiting.borrow_mut().take();
                if let Some(v) = v {
                    f(v);
                }
            });
        }
    }
}

/// Keeps a control from reporting a change that came from outside.
#[derive(Clone, Default)]
struct Quiet(Rc<Cell<bool>>);

impl Quiet {
    fn run(&self, f: impl FnOnce()) {
        self.0.set(true);
        f();
        self.0.set(false);
    }
    fn active(&self) -> bool {
        self.0.get()
    }
}

pub fn editor(setting: &'static Setting, get: Get, set: Set) -> Editor {
    if setting.optional {
        return optional(setting, get, set);
    }
    bare_editor(setting, get, set)
}

/// A setting that can be left alone: a tick box in front of the control.
fn optional(setting: &'static Setting, get: Get, set: Set) -> Editor {
    let quiet = Quiet::default();
    let fallback = usual(setting);
    let shown: Get = {
        let (get, fallback) = (get.clone(), fallback.clone());
        Rc::new(move || match get() {
            Value::None => fallback.clone(),
            v => v,
        })
    };
    let inner = bare_editor(setting, shown, set.clone());
    let tick = gtk::CheckButton::builder().valign(gtk::Align::Center).tooltip_text(tr("Use this")).build();
    tick.update_property(&[Property::Label(&format!("{}: {}", tr("Use"), tr(setting.title)))]);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.append(&tick);
    row.append(&inner.widget);
    let refresh: Rc<dyn Fn()> = {
        let (tick, get, quiet, widget) = (tick.clone(), get.clone(), quiet.clone(), inner.widget.clone());
        Rc::new(move || {
            let on = get() != Value::None;
            quiet.run(|| tick.set_active(on));
            widget.set_sensitive(on);
            (inner.refresh)();
        })
    };
    refresh();
    tick.connect_toggled(move |t| {
        if !quiet.active() {
            set(Some(if t.is_active() { fallback.clone() } else { Value::None }));
        }
    });
    Editor { widget: row.upcast(), refresh, wide: inner.wide }
}

/// A sensible first value for a setting that had none.
fn usual(setting: &Setting) -> Value {
    match setting.kind {
        Kind::Bool => Value::Bool(true),
        Kind::Int { min, max, .. } => Value::Int(0.clamp(min, max)),
        // The middle where there are two sides, 1 where it is a share of something, and else the end that changes nothing.
        Kind::Float { min, .. } if min < 0.0 => Value::Float(0.0),
        Kind::Float { min, max, .. } => Value::Float(if max < 1.0 { min } else { 1f64.max(min) }),
        Kind::Text { kind: TextKind::Color, .. } => Value::Text("#F2B01E".into()),
        Kind::Text { .. } => Value::Text(String::new()),
        Kind::Choice(c) => Value::Text(c[0].value.into()),
        Kind::Gradient => Value::Gradient(Gradient::solid("#F2B01E")),
        Kind::List { .. } => Value::List(vec![]),
        Kind::Records { .. } => Value::Records(vec![]),
    }
}

fn bare_editor(setting: &'static Setting, get: Get, set: Set) -> Editor {
    match setting.kind {
        Kind::Bool => switch(setting, get, set),
        Kind::Int { min, max, step, unit } => number(setting, (min as f64, max as f64, step as f64, 0, unit), get, set),
        Kind::Float { min, max, step, unit } => {
            let digits = if step < 0.1 { 2 } else { 1 };
            number(setting, (min, max, step, digits, unit), get, set)
        }
        Kind::Choice(choices) => choice(setting, choices, get, set),
        Kind::Gradient => gradient(setting, get, set),
        Kind::Text { kind: TextKind::Color, .. } => color(setting, get, set),
        Kind::Text { kind, suggest } => text(setting, kind, suggest, get, set),
        Kind::List { choices, kind, suggest } => list(setting, choices, kind, suggest, get, set),
        Kind::Records { settings, .. } => records::editor(setting, settings, get, set),
    }
}

fn switch(setting: &'static Setting, get: Get, set: Set) -> Editor {
    let quiet = Quiet::default();
    let w = gtk::Switch::builder().valign(gtk::Align::Center).build();
    describe(&w, setting);
    let refresh: Rc<dyn Fn()> = {
        let (w, quiet) = (w.clone(), quiet.clone());
        Rc::new(move || quiet.run(|| w.set_active(get() == Value::Bool(true))))
    };
    refresh();
    w.connect_active_notify(move |w| {
        if !quiet.active() {
            set(Some(Value::Bool(w.is_active())));
        }
    });
    Editor { widget: w.upcast(), refresh, wide: false }
}

fn number(setting: &'static Setting, (min, max, step, digits, unit): (f64, f64, f64, u32, &str), get: Get, set: Set) -> Editor {
    let quiet = Quiet::default();
    let whole = matches!(setting.kind, Kind::Int { .. });
    // Without real limits a slider would be useless, so only the box is shown.
    let endless = max - min > 100_000.0;
    let adjustment = gtk::Adjustment::new(min, min, max, step, step * 10.0, 0.0);
    let spin = gtk::SpinButton::new(Some(&adjustment), step, digits);
    spin.set_width_chars(4);
    spin.set_max_width_chars(6);
    spin.set_valign(gtk::Align::Center);
    describe(&spin, setting);
    let mut row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&spin);
    if !unit.is_empty() {
        let label = gtk::Label::new(Some(unit));
        label.add_css_class("muted");
        row.append(&label);
    }
    if !endless {
        let scale = gtk::Scale::new(gtk::Orientation::Horizontal, Some(&adjustment));
        scale.set_width_request(130);
        scale.set_draw_value(false);
        describe(&scale, setting);
        // In a narrow window the slider lies above the number.
        row = crate::fold::beside(&scale, &row, 8, 130);
    }
    let refresh: Rc<dyn Fn()> = {
        let (adjustment, quiet) = (adjustment.clone(), quiet.clone());
        Rc::new(move || {
            let v = match get() {
                Value::Int(i) => i as f64,
                Value::Float(f) => f,
                _ => return,
            };
            quiet.run(|| adjustment.set_value(v));
        })
    };
    refresh();
    let send = calm(move |v| set(Some(v)));
    adjustment.connect_value_changed(move |a| {
        if quiet.active() {
            return;
        }
        let v = a.value();
        send(if whole {
            Value::Int(v.round() as i64)
        } else {
            // Without this a slider gives numbers such as 0.35000000000000003.
            Value::Float((v * 1000.0).round() / 1000.0)
        });
    });
    Editor { widget: row.upcast(), refresh, wide: false }
}

/// Gives a drop-down list its name for screen readers. GTK names it after what is chosen,
/// so people would hear "Standard device" and not what it is for.
pub fn name_list(w: &gtk::DropDown, name: &str) {
    let name = name.to_string();
    let say = move |w: &gtk::DropDown| {
        w.reset_relation(gtk::AccessibleRelation::LabelledBy);
        let value = w.selected_item().and_downcast::<gtk::StringObject>().map(|s| s.string()).unwrap_or_default();
        w.update_property(&[Property::Label(&name), Property::ValueText(&value)]);
    };
    say(w);
    w.connect_selected_item_notify(say);
}

fn choice(setting: &'static Setting, choices: &'static [ChoiceInfo], get: Get, set: Set) -> Editor {
    let quiet = Quiet::default();
    let titles: Vec<String> = choices.iter().map(|c| tr(c.title)).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let w = gtk::DropDown::from_strings(&titles);
    w.set_valign(gtk::Align::Center);
    if choices.len() > 12 {
        w.set_enable_search(true);
        w.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<gtk::Expression>, "string")));
    }
    describe(&w, setting);
    let refresh: Rc<dyn Fn()> = {
        let (w, quiet) = (w.clone(), quiet.clone());
        Rc::new(move || {
            if let Value::Text(t) = get()
                && let Some(i) = choices.iter().position(|c| c.value == t)
            {
                quiet.run(|| w.set_selected(i as u32));
                // GTK names a drop-down after its value. People need to hear which setting it is.
                w.reset_relation(gtk::AccessibleRelation::LabelledBy);
                describe(&w, setting);
                w.update_property(&[Property::ValueText(&tr(choices[i].title))]);
            }
        })
    };
    refresh();
    w.connect_selected_notify(move |w| {
        if !quiet.active()
            && let Some(c) = choices.get(w.selected() as usize)
        {
            set(Some(Value::Text(c.value.into())));
        }
    });
    Editor { widget: w.upcast(), refresh, wide: false }
}

fn rgba(text: &str) -> gdk::RGBA {
    let [r, g, b, a] = parse_color(text).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    gdk::RGBA::new(r, g, b, a)
}

fn color_text(c: &gdk::RGBA) -> String {
    let byte = |v: f32| (v * 255.0).round() as u8;
    let solid = format!("#{:02X}{:02X}{:02X}", byte(c.red()), byte(c.green()), byte(c.blue()));
    if byte(c.alpha()) == 255 { solid } else { format!("{solid}{:02X}", byte(c.alpha())) }
}

fn color_button(title: &str, send: impl Fn(String) + 'static, quiet: Quiet) -> gtk::ColorDialogButton {
    let dialog = gtk::ColorDialog::builder().title(title).with_alpha(true).build();
    let w = gtk::ColorDialogButton::new(Some(dialog));
    w.set_valign(gtk::Align::Center);
    w.connect_rgba_notify(move |w| {
        if !quiet.active() {
            send(color_text(&w.rgba()));
        }
    });
    w
}

fn color(setting: &'static Setting, get: Get, set: Set) -> Editor {
    let quiet = Quiet::default();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let entry = gtk::Entry::builder().width_chars(6).max_width_chars(10).valign(gtk::Align::Center).build();
    entry.add_css_class("mono");
    describe(&entry, setting);
    let button = {
        let set = set.clone();
        color_button(&tr(setting.title), move |t| set(Some(Value::Text(t))), quiet.clone())
    };
    describe(&button, setting);
    row.append(&entry);
    row.append(&button);
    let refresh: Rc<dyn Fn()> = {
        let (entry, button, quiet) = (entry.clone(), button.clone(), quiet.clone());
        Rc::new(move || {
            if let Value::Text(t) = get() {
                quiet.run(|| {
                    if entry.text() != t {
                        entry.set_text(&t);
                    }
                    button.set_rgba(&rgba(&t));
                });
            }
        })
    };
    refresh();
    on_done(&entry, move |t| set(Some(Value::Text(t))));
    Editor { widget: row.upcast(), refresh, wide: false }
}

/// Runs `f` when the user presses Enter or leaves the box with new text.
fn on_done(entry: &gtk::Entry, f: impl Fn(String) + 'static) {
    let f = Rc::new(f);
    let last = Rc::new(RefCell::new(entry.text().to_string()));
    let done = move |e: &gtk::Entry| {
        let now = e.text().to_string();
        if *last.borrow() != now {
            last.borrow_mut().clone_from(&now);
            f(now);
        }
    };
    let done = Rc::new(done);
    let on_leave = done.clone();
    entry.connect_activate(move |e| done(e));
    let focus = gtk::EventControllerFocus::new();
    let e = entry.downgrade();
    focus.connect_leave(move |_| {
        if let Some(e) = e.upgrade() {
            on_leave(&e);
        }
    });
    entry.add_controller(focus);
}

fn gradient(setting: &'static Setting, get: Get, set: Set) -> Editor {
    let row = gtk::Box::builder().spacing(6).accessible_role(gtk::AccessibleRole::Group).build();
    describe(&row, setting);
    let shown: Rc<RefCell<Option<Gradient>>> = Rc::default();
    let refresh: Rc<dyn Fn()> = {
        let row = row.clone();
        Rc::new(move || {
            let Value::Gradient(g) = get() else { return };
            if shown.borrow().as_ref() == Some(&g) {
                return;
            }
            // Rebuilding is only needed when the number of colours changes.
            while let Some(c) = row.first_child() {
                row.remove(&c);
            }
            for i in 0..g.colors.len() {
                let quiet = Quiet::default();
                let (g2, set2) = (g.clone(), set.clone());
                let b = color_button(
                    &tr(setting.title),
                    move |t| {
                        let mut g = g2.clone();
                        g.colors[i] = t;
                        set2(Some(Value::Gradient(g)));
                    },
                    quiet.clone(),
                );
                quiet.run(|| b.set_rgba(&rgba(&g.colors[i])));
                b.update_property(&[Property::Label(&format!("{} {}", tr(setting.title), i + 1))]);
                row.append(&b);
            }
            let change = |icon: &str, tip: String, f: fn(&mut Gradient)| {
                let b = icon_button(icon, &tip);
                let (g, set) = (g.clone(), set.clone());
                b.connect_clicked(move |_| {
                    let mut g = g.clone();
                    f(&mut g);
                    set(Some(Value::Gradient(g)));
                });
                row.append(&b);
            };
            if g.colors.len() < 4 {
                change("list-add-symbolic", tr("Add a colour"), |g| g.colors.push(g.colors[g.colors.len() - 1].clone()));
            }
            if g.colors.len() > 1 {
                change("list-remove-symbolic", tr("Remove the last colour"), |g| {
                    g.colors.pop();
                });
                let angle = gtk::SpinButton::with_range(0.0, 360.0, 15.0);
                angle.set_value(g.angle as f64);
                angle.set_valign(gtk::Align::Center);
                angle.update_property(&[Property::Label(&tr("Angle"))]);
                angle.set_tooltip_text(Some(&tr("Angle")));
                let (g, set) = (g.clone(), set.clone());
                let send = calm(move |v| set(Some(v)));
                angle.connect_value_changed(move |a| {
                    let mut g = g.clone();
                    g.angle = a.value() as i64;
                    send(Value::Gradient(g));
                });
                row.append(&angle);
            }
            *shown.borrow_mut() = Some(g);
        })
    };
    refresh();
    Editor { widget: row.upcast(), refresh, wide: false }
}

pub fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).build();
    b.add_css_class("flat");
    b.update_property(&[Property::Label(tip)]);
    b
}

/// A button with a short text and a longer name for screen readers, such as "Test: Headset". GTK takes the
/// text for the name when it made the label itself, so this makes its own.
pub fn named_button(text: &str, name: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(&gtk::Label::new(Some(text))).valign(gtk::Align::Center).build();
    b.update_property(&[Property::Label(name)]);
    b
}

fn text(setting: &'static Setting, kind: TextKind, suggest: &'static str, get: Get, set: Set) -> Editor {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let entry = gtk::Entry::builder().width_chars(4).max_width_chars(24).valign(gtk::Align::Center).build();
    describe(&entry, setting);
    row.append(&entry);
    let refresh: Rc<dyn Fn()> = {
        let entry = entry.clone();
        Rc::new(move || {
            if let Value::Text(t) = get()
                && entry.text() != t
            {
                entry.set_text(&t);
            }
        })
    };
    refresh();
    let choose: Rc<dyn Fn(String)> = {
        let set = set.clone();
        Rc::new(move |t: String| set(Some(Value::Text(t))))
    };
    match kind {
        TextKind::Path => row.append(&path_button(choose.clone())),
        TextKind::Font => row.append(&font_button(choose.clone())),
        TextKind::App => row.append(&app_button(choose.clone())),
        TextKind::Keys => row.append(&key_button(choose.clone())),
        _ if !suggest.is_empty() => row.append(&suggestions(suggest, choose.clone())),
        _ => {}
    }
    on_done(&entry, move |t| choose(t));
    Editor { widget: row.upcast(), refresh, wide: false }
}

/// A button that opens a list to pick from.
fn popup_list(
    icon: &str,
    tip: &str,
    rows: impl Fn() -> Vec<(String, Option<gio::Icon>, String)> + 'static,
    pick: Rc<dyn Fn(String)>,
) -> gtk::MenuButton {
    let b = gtk::MenuButton::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).build();
    b.update_property(&[Property::Label(tip)]);
    let popover = gtk::Popover::new();
    b.set_popover(Some(&popover));
    // Filled when opened: listing programs takes time that most visits don't need.
    popover.connect_show(move |p| {
        let list = gtk::ListBox::new();
        let rows = rows();
        for (title, icon, _) in &rows {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            if let Some(i) = icon {
                line.append(&gtk::Image::builder().gicon(i).pixel_size(20).build());
            }
            line.append(&gtk::Label::builder().label(title).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(34).build());
            list.append(&line);
        }
        let (pick, weak) = (pick.clone(), p.downgrade());
        list.connect_row_activated(move |_, row| {
            pick(rows[row.index() as usize].2.clone());
            if let Some(p) = weak.upgrade() {
                p.popdown();
            }
        });
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(320)
            .build();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        p.set_child(Some(&scroll));
        list.grab_focus();
    });
    b
}

fn suggestions(suggest: &'static str, pick: Rc<dyn Fn(String)>) -> gtk::MenuButton {
    popup_list(
        "pan-down-symbolic",
        &tr("Suggestions"),
        move || suggest.split('|').map(|s| (s.to_string(), None, s.to_string())).collect(),
        pick,
    )
}

/// Installed programs, by name.
pub fn programs() -> Vec<gio::AppInfo> {
    let mut all: Vec<_> = gio::AppInfo::all().into_iter().filter(gio::prelude::AppInfoExt::should_show).collect();
    all.sort_by_key(|a| a.name().to_lowercase());
    all
}

fn app_button(pick: Rc<dyn Fn(String)>) -> gtk::MenuButton {
    popup_list(
        "view-app-grid-symbolic",
        &tr("Choose a program"),
        || {
            programs()
                .into_iter()
                .filter_map(|a| Some((a.name().into(), a.icon(), a.id()?.trim_end_matches(".desktop").to_string())))
                .collect()
        },
        pick,
    )
}

fn path_button(pick: Rc<dyn Fn(String)>) -> gtk::Button {
    let b = icon_button("document-open-symbolic", &tr("Choose a file"));
    b.connect_clicked(move |b| {
        let window = b.root().and_downcast::<gtk::Window>();
        let pick = pick.clone();
        gtk::FileDialog::builder().title(tr("Choose a file")).build().open(window.as_ref(), gio::Cancellable::NONE, move |r| {
            if let Some(p) = r.ok().and_then(|f| f.path()) {
                pick(p.to_string_lossy().into_owned());
            }
        });
    });
    b
}

fn font_button(pick: Rc<dyn Fn(String)>) -> gtk::Button {
    let b = icon_button("font-x-generic-symbolic", &tr("Choose a font"));
    b.connect_clicked(move |b| {
        let window = b.root().and_downcast::<gtk::Window>();
        let pick = pick.clone();
        gtk::FontDialog::new().choose_family(window.as_ref(), None::<&pango::FontFamily>, gio::Cancellable::NONE, move |r| {
            if let Ok(f) = r {
                pick(f.name().into());
            }
        });
    });
    b
}

/// The key combination for a GDK event, in our spelling.
pub fn combo(keyval: gdk::Key, keycode: u32, state: gdk::ModifierType) -> Option<String> {
    let display = gdk::Display::default()?;
    // The key without Shift, so Shift+1 isn't read as "!".
    let plain = display.map_keycode(keycode).and_then(|m| m.into_iter().find(|(k, _)| k.level() == 0).map(|(_, v)| v)).unwrap_or(keyval);
    let name = plain.name()?.to_string();
    if ["Super_", "Control_", "Alt_", "Shift_", "Meta_", "Hyper_", "ISO_"].iter().any(|m| name.starts_with(m)) {
        return None;
    }
    let mut parts = Vec::new();
    for (mask, m) in [
        (gdk::ModifierType::SUPER_MASK, "Super"),
        (gdk::ModifierType::CONTROL_MASK, "Ctrl"),
        (gdk::ModifierType::ALT_MASK, "Alt"),
        (gdk::ModifierType::SHIFT_MASK, "Shift"),
    ] {
        if state.contains(mask) {
            parts.push(m.to_string());
        }
    }
    parts.push(
        plain
            .to_unicode()
            .filter(|c| !c.is_control() && *c != ' ' && !name.starts_with("KP_"))
            .map_or(name, |c| if c == '+' { "plus".into() } else { c.to_string() }),
    );
    keys::normalize(&parts.join("+")).ok()
}

/// Records a key combination by pressing it.
fn key_button(pick: Rc<dyn Fn(String)>) -> gtk::ToggleButton {
    let idle = tr("Press keys to record");
    let b = gtk::ToggleButton::builder().icon_name("input-keyboard-symbolic").tooltip_text(&idle).valign(gtk::Align::Center).build();
    b.update_property(&[Property::Label(&idle)]);
    let picture = || gtk::Image::from_icon_name("input-keyboard-symbolic").upcast();
    records_keys(&b, picture, pick);
    b
}

/// Lets a button wait for keys while it is pressed. `idle` makes what is on it otherwise.
pub fn records_keys(b: &gtk::ToggleButton, idle: impl Fn() -> gtk::Widget + 'static, pick: Rc<dyn Fn(String)>) {
    b.set_child(Some(&idle()));
    let controller = gtk::EventControllerKey::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = b.downgrade();
    controller.connect_key_pressed(move |_, key, code, state| {
        let Some(b) = weak.upgrade().filter(|b| b.is_active()) else { return glib::Propagation::Proceed };
        if let Some(c) = combo(key, code, state) {
            pick(c);
            b.set_active(false);
        }
        glib::Propagation::Stop
    });
    b.add_controller(controller);
    // The window that has them now. Kept here, because the button may be taken out of it while it still waits.
    let taken: Rc<RefCell<Option<gdk::Toplevel>>> = Rc::default();
    let back = {
        let taken = taken.clone();
        move || {
            if let Some(t) = taken.take() {
                t.restore_system_shortcuts();
            }
        }
    };
    let gone = back.clone();
    b.connect_unrealize(move |_| gone());
    b.connect_toggled(move |b| {
        if b.is_active() {
            // A screen reader presses it without giving it the keyboard, and the keys would go elsewhere.
            b.grab_focus();
            b.set_child(Some(&gtk::Label::new(Some(&tr("Press keys…")))));
            // Ask the desktop to hand over its own shortcuts while recording.
            let top = b.root().and_then(|r| r.native()).and_then(|n| n.surface()).and_downcast::<gdk::Toplevel>();
            if let Some(t) = &top {
                t.inhibit_system_shortcuts(None::<&gdk::Event>);
            }
            taken.replace(top);
        } else {
            b.set_child(Some(&idle()));
            back();
        }
    });
}

type Edit = Box<dyn Fn(&mut Vec<String>)>;

/// The words for one item of a list.
fn item_title(choices: &[ChoiceInfo], kind: TextKind, value: &str) -> String {
    if let Some(c) = choices.iter().find(|c| c.value == value) {
        return tr(c.title);
    }
    if kind == TextKind::App
        && let Some(a) = gio_unix::DesktopAppInfo::new(&format!("{value}.desktop"))
    {
        return a.name().into();
    }
    value.into()
}

fn list(setting: &'static Setting, choices: &'static [ChoiceInfo], kind: TextKind, suggest: &'static str, get: Get, set: Set) -> Editor {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    describe(&rows, setting);
    outer.append(&rows);
    let current: Get = get.clone();
    let items = move || if let Value::List(l) = current() { l } else { vec![] };
    let items = Rc::new(items);
    let add: Rc<dyn Fn(String)> = {
        let (items, set) = (items.clone(), set.clone());
        Rc::new(move |t: String| {
            let mut l = items();
            l.push(t);
            set(Some(Value::List(l)));
        })
    };
    let adder = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    if choices.is_empty() {
        let entry = gtk::Entry::builder().hexpand(true).placeholder_text(tr("Add…")).build();
        entry.update_property(&[Property::Label(&format!("{}: {}", tr("Add to"), tr(setting.title)))]);
        let add2 = add.clone();
        entry.connect_activate(move |e| {
            if !e.text().is_empty() {
                add2(e.text().into());
                e.set_text("");
            }
        });
        adder.append(&entry);
        match kind {
            TextKind::App => adder.append(&app_button(add)),
            _ if !suggest.is_empty() => adder.append(&suggestions(suggest, add)),
            _ => {}
        }
    } else {
        let b = popup_list(
            "list-add-symbolic",
            &tr("Add"),
            move || choices.iter().map(|c| (tr(c.title), None, c.value.to_string())).collect(),
            add,
        );
        b.set_halign(gtk::Align::Start);
        adder.append(&b);
    }
    outer.append(&adder);

    let shown: Rc<RefCell<Option<Vec<String>>>> = Rc::default();
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let l = items();
        if shown.borrow().as_ref() == Some(&l) {
            return;
        }
        rows.remove_all();
        for (i, value) in l.iter().enumerate() {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            let title = item_title(choices, kind, value);
            line.append(&gtk::Label::builder().label(&title).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
            let change = |icon: &str, tip: String, on: bool, f: Edit| {
                let b = icon_button(icon, &format!("{tip}: {title}"));
                b.set_sensitive(on);
                let (l, set) = (l.clone(), set.clone());
                b.connect_clicked(move |_| {
                    let mut l = l.clone();
                    f(&mut l);
                    set(Some(Value::List(l)));
                });
                line.append(&b);
            };
            change("go-up-symbolic", tr("Move up"), i > 0, Box::new(move |l| l.swap(i, i - 1)));
            change("go-down-symbolic", tr("Move down"), i + 1 < l.len(), Box::new(move |l| l.swap(i, i + 1)));
            change(
                "list-remove-symbolic",
                tr("Remove"),
                true,
                Box::new(move |l| {
                    l.remove(i);
                }),
            );
            rows.append(&line);
        }
        *shown.borrow_mut() = Some(l);
    });
    refresh();
    Editor { widget: outer.upcast(), refresh, wide: true }
}

/// A row with a name, a line of help and anything that changes or says it.
pub fn fact(title: &str, help: &str, end: &impl IsA<gtk::Widget>) -> gtk::ListBoxRow {
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let l = gtk::Label::builder().label(title).xalign(0.0).wrap(true).build();
    l.add_css_class("what");
    words.append(&l);
    if !help.is_empty() {
        let h = gtk::Label::builder().label(help).xalign(0.0).wrap(true).build();
        h.add_css_class("muted");
        h.add_css_class("help");
        words.append(&h);
    }
    gtk::ListBoxRow::builder().child(&crate::fold::beside(&words, end, 20, 170)).activatable(false).focusable(false).build()
}

thread_local! {
    /// Whether the rows show the code of each setting, and the buttons that belong to it.
    static CODE: Cell<bool> = const { Cell::new(false) };
    static CODES: RefCell<Vec<gtk::glib::WeakRef<gtk::Box>>> = const { RefCell::new(Vec::new()) };
}

/// Shows or hides the code and "back to the theme's value" beside every setting.
pub fn show_code(on: bool) {
    CODE.set(on);
    CODES.with_borrow_mut(|all| {
        all.retain(|w| {
            w.upgrade().is_some_and(|b| {
                b.set_visible(on);
                true
            })
        });
    });
}

/// Where a value comes from when it was chosen for exactly this scope.
pub(crate) fn own_origin(scope: &iterum_config::Scope) -> Origin {
    match scope {
        iterum_config::Scope::Everything => Origin::User,
        iterum_config::Scope::Design(_) => Origin::Design,
        iterum_config::Scope::App(_) => Origin::App,
    }
}

/// Says that the user's CSS decides one of these settings, and leads there. What is chosen in Settings is kept, but doesn't
/// show as long as the CSS says something else.
pub fn css_note(live: &Live, settings: Vec<(&'static str, &'static str)>) -> gtk::Button {
    let words = gtk::Label::builder().xalign(0.0).wrap(true).build();
    words.add_css_class("small");
    let b = gtk::Button::builder().child(&words).halign(gtk::Align::Start).visible(false).build();
    b.add_css_class("flat");
    b.connect_clicked(|_| {
        if let Err(e) = crate::alone::command("iterum-settings").arg("css").spawn() {
            eprintln!("The page for CSS can't be opened: {e}");
        }
    });
    let refresh = {
        let (live, b) = (live.clone(), b.downgrade());
        move || {
            let Some(b) = b.upgrade() else { return };
            let mut places: Vec<String> = live.with(|c| {
                let place = |(part, key): &(&str, &str)| {
                    let (file, line) = c.css_place(part, key)?;
                    Some(format!("{}, {line}", file.file_name()?.to_string_lossy()))
                };
                settings.iter().filter_map(place).collect()
            });
            places.dedup();
            let text = format!("{} ({})", tr("Your CSS decides this"), places.join("; "));
            words.set_label(&text);
            b.update_property(&[Property::Label(&text)]);
            b.set_visible(!places.is_empty());
        }
    };
    refresh();
    live.follow(&b, move |_| refresh());
    b
}

/// A full row for Settings: title, help, control, and a menu with the code.
pub fn row(live: &Live, info: &'static ComponentInfo, setting: &'static Setting) -> gtk::ListBoxRow {
    let error = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    error.add_css_class("bad");
    error.set_accessible_role(gtk::AccessibleRole::Alert);
    let get: Get = {
        let live = live.clone();
        Rc::new(move || live.value(info.name, setting.key))
    };
    let set: Set = {
        let (live, error) = (live.clone(), error.clone());
        Rc::new(move |v| match live.set(info.name, setting.key, v) {
            Ok(()) => error.set_visible(false),
            Err(e) => {
                error.set_label(&e.to_string());
                error.set_visible(true);
            }
        })
    };
    let editor = match (info.name, setting.key) {
        ("wallpaper", "picture") => crate::pictures::wallpapers(live, get.clone(), set.clone(), editor(setting, get, set.clone())),
        _ => editor(setting, get, set.clone()),
    };

    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let what = gtk::Label::builder().label(tr(setting.title)).xalign(0.0).wrap(true).build();
    what.add_css_class("what");
    let title = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    title.append(&what);
    let about = crate::about::button(live, info, setting);
    title.append(&about);
    words.append(&title);
    let help = gtk::Label::builder().label(with_code(&tr(setting.help))).use_markup(true).xalign(0.0).wrap(true).build();
    help.add_css_class("muted");
    help.add_css_class("help");
    words.append(&help);

    let reset = icon_button("edit-undo-symbolic", &format!("{}: {}", tr("Back to the theme's value"), tr(setting.title)));
    {
        let set = set.clone();
        reset.connect_clicked(move |_| set(None));
    }
    let code = code_button(live, info, setting);

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    if editor.wide {
        top.append(&words);
    } else {
        let both = crate::fold::beside(&words, &editor.widget, 16, 210);
        both.set_hexpand(true);
        top.append(&both);
    }
    // Keeps its place when there is nothing to reset, so the row doesn't jump.
    let place = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    place.set_width_request(34);
    place.append(&reset);
    let extra = gtk::Box::builder().visible(CODE.get()).valign(gtk::Align::Center).build();
    extra.append(&place);
    extra.append(&code);
    CODES.with_borrow_mut(|c| c.push(extra.downgrade()));
    top.append(&extra);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
    all.append(&top);
    if editor.wide {
        all.append(&editor.widget);
    }
    all.append(&error);
    all.append(&css_note(live, vec![(info.name, setting.key)]));
    let row = gtk::ListBoxRow::builder().child(&all).activatable(false).focusable(false).build();
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, k, _, _| {
        if k != gdk::Key::F1 {
            return gtk::glib::Propagation::Proceed;
        }
        about.popup();
        gtk::glib::Propagation::Stop
    });
    row.add_controller(keys);

    let refresh = {
        let live = live.clone();
        move || {
            let own = live.with(|c| c.origin(info.name, setting.key) == own_origin(c.scope()));
            reset.set_visible(own);
            (editor.refresh)();
        }
    };
    refresh();
    live.follow(&row, move |changed| {
        if changed.contains(&info.name) {
            refresh();
        }
    });
    row
}

/// Shows the lines in the config file that stand for the current value.
fn code_button(live: &Live, info: &'static ComponentInfo, setting: &'static Setting) -> gtk::MenuButton {
    let tip = format!("{}: {}", tr("Show the code"), tr(setting.title));
    let b = gtk::MenuButton::builder().icon_name("iterum-code-symbolic").tooltip_text(&tip).valign(gtk::Align::Center).build();
    b.add_css_class("flat");
    b.update_property(&[Property::Label(&tip)]);
    let popover = gtk::Popover::new();
    b.set_popover(Some(&popover));
    let live = live.clone();
    popover.connect_show(move |p| {
        let value = live.value(info.name, setting.key);
        let mut code = iterum_config::snippet(info, setting, &value);
        if code.lines().count() > 24 {
            code = code.lines().take(24).collect::<Vec<_>>().join("\n") + "\n…";
        }
        let file = live.with(|c| c.paths().user.join(format!("{}.kdl", info.file)));
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
            m(column.upcast_ref(), 8);
        }
        let place = gtk::Label::builder().label(file.to_string_lossy()).xalign(0.0).selectable(true).build();
        place.add_css_class("muted");
        place.add_css_class("small");
        column.append(&place);
        let text = gtk::Label::builder().label(code.trim_end()).xalign(0.0).selectable(true).build();
        text.add_css_class("code");
        text.update_property(&[Property::Label(&code)]);
        column.append(&text);
        let command = format!("iterumctl get {}.{}", info.name, setting.key);
        let line = gtk::Label::builder().label(format!("{} {command}", tr("Or by command:"))).xalign(0.0).selectable(true).build();
        line.add_css_class("small");
        line.add_css_class("muted");
        column.append(&line);
        let copy = gtk::Button::with_label(&tr("Copy the code"));
        copy.connect_clicked(move |b| b.clipboard().set_text(&code));
        column.append(&copy);
        p.set_child(Some(&column));
    });
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_in_a_help_text_is_shown_as_code() {
        assert_eq!(with_code("Such as `a<b>`, & more"), "Such as <tt>a&lt;b&gt;</tt>, &amp; more");
        assert_eq!(with_code("one ` alone"), "one ` alone");
    }
}
