// SPDX-License-Identifier: GPL-3.0-or-later
//! The user's own CSS in our programs and on the desktop (SPEC section 5.10).
//!
//! `iterum_css` turns the names and properties into those of GTK, and GTK draws them. What GTK's style sheets can't say at
//! all, such as `display: none`, `order` or `content`, is done here with the widgets themselves.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::{gdk, glib, pango, prelude::*};
use iterum_config::{Config, Origin};
use iterum_css::gtk::{Extra, Written, write};
use iterum_css::select::{self, Compound};
use iterum_css::{names, value};

use crate::Live;
use crate::theme::{self, Look};

/// The name of a colour in our own style sheet.
fn color_name(variable: &str) -> String {
    match variable {
        "background" => "bg".into(),
        "hover" => "lift".into(),
        "pressed" => "lift2".into(),
        "hairline" => "hair".into(),
        v => v.replace('-', "_"),
    }
}

/// A variable of the theme, as CSS text.
pub(crate) fn variable(look: &Look, colors: &[(&'static str, String)], name: &str) -> Option<String> {
    if !names::VARIABLES.iter().any(|(v, _)| *v == name) {
        return None;
    }
    let t = &look.theme;
    let quoted = |f: &str| format!("\"{}\"", f.replace(['"', '\\', '\n'], ""));
    Some(match name {
        "radius" => format!("{}px", t.corners),
        "radius-small" => format!("{}px", t.corners / 2),
        "opacity" => t.opacity.to_string(),
        "font" => quoted(&t.font),
        "heading-font" => quoted(if t.heading_font.trim().is_empty() { &t.font } else { &t.heading_font }),
        "code-font" => quoted(&t.code_font),
        "font-size" => format!("{}pt", t.font_size),
        _ => {
            let n = color_name(name);
            colors.iter().find(|(k, _)| *k == n).map(|(_, c)| c.clone())?
        }
    })
}

/// Colours of the theme that the CSS changes: `:root { --surface: #101418; }`. Everything that uses them follows, also
/// programs that aren't ours.
pub fn changed_colors(c: &Config, look: &Look) -> Vec<(String, String)> {
    let mut given: Vec<(String, String)> = vec![];
    for l in c.sheets() {
        given.extend(l.sheet.variables(c.situation()));
    }
    if given.is_empty() {
        return vec![];
    }
    let colors = theme::colors(look);
    let own = |n: &str| given.iter().rfind(|(k, _)| k == n).map(|(_, v)| v.clone());
    let mut out = vec![];
    for (name, _) in names::VARIABLES {
        // The accent and sizes are settings of the theme, and are there already.
        let is_color = colors.iter().any(|(k, _)| *k == color_name(name)) && *name != "accent";
        let Some(text) = own(name).filter(|_| is_color) else { continue };
        let of = |n: &str| if n == *name { variable(look, &colors, n) } else { own(n).or_else(|| variable(look, &colors, n)) };
        if let Some(c) = value::resolve(&text, look.dark, &of).and_then(|v| value::color(&v)) {
            out.push((color_name(name), c));
        }
    }
    out
}

/// The rules of one layer for a program.
pub fn written(c: &Config, look: &Look, origin: Origin, app: Option<&str>) -> Written {
    let colors = theme::colors(look);
    let Some(l) = c.sheets().iter().find(|l| l.origin == origin) else { return Written::default() };
    write(&l.sheet, c.situation(), app, &|n| variable(look, &colors, n))
}

/// What the CSS says for a program that isn't ours, in the words of GTK. `old` for GTK 3.
pub fn for_others(c: &Config, look: &Look, app: Option<&str>, old: bool) -> String {
    let colors = theme::colors(look);
    let now = iterum_css::Situation { dark: look.dark, ..c.situation() };
    let all: String = c.sheets().iter().map(|l| write(&l.sheet, now, app, &|n| variable(look, &colors, n)).css).collect();
    if old { iterum_css::gtk::old(&all) } else { all }
}

/// The same for Qt, which has kinds of parts and no rules: what is said about `button` becomes the look of all buttons.
pub fn for_qt(c: &Config, look: &Look, app: Option<&str>) -> iterum_components::Parts {
    use iterum_components::{PartKind, PartLook};
    let colors = theme::colors(look);
    let now = iterum_css::Situation { dark: look.dark, ..c.situation() };
    let mut out = look.parts.clone();
    for (name, kind) in [
        ("button", PartKind::Button),
        ("input", PartKind::Field),
        ("switch", PartKind::Switch),
        ("checkbox", PartKind::Check),
        ("slider", PartKind::Slider),
        ("progress", PartKind::Progress),
        ("li", PartKind::List),
        ("menu", PartKind::Menu),
        ("tab", PartKind::Tab),
        (".card", PartKind::Card),
        ("tooltip", PartKind::Tooltip),
        ("scrollbar", PartKind::ScrollBar),
        ("titlebar", PartKind::TitleRow),
        ("h1", PartKind::Heading),
    ] {
        let said: Vec<(String, String)> =
            c.sheets().iter().flat_map(|l| iterum_css::gtk::plain(&l.sheet, now, app, name, &|n| variable(look, &colors, n))).collect();
        if said.is_empty() {
            continue;
        }
        let before = out.of(kind).cloned();
        let mut p = before.clone().unwrap_or(PartLook { part: kind, ..PartLook::default() });
        let px = |v: &str| value::split(v, ' ').first().and_then(|w| value::length(w)).map(|n| n.max(0.0).round() as u32);
        for (property, v) in &said {
            let own = value::split(v, ' ').iter().find_map(|w| value::color(w));
            match property.as_str() {
                "background" | "background-color" => {
                    p.color = own.or_else(|| value::gradient(v).and_then(|(c, _)| c.first().cloned())).or(p.color)
                }
                "color" => p.text = own.or(p.text),
                "border-radius" => p.corners = px(v).or(p.corners),
                "padding" => p.space = px(v).or(p.space),
                "border-width" => p.border = px(v).or(p.border),
                "border-color" => p.border_color = own.or(p.border_color),
                "border" => {
                    p.border = Some(if v == "none" { 0 } else { px(v).unwrap_or(1) });
                    p.border_color = own.or(p.border_color);
                }
                "font-family" => p.font = value::split(v, ',').first().map(|f| f.trim_matches(['"', '\'']).to_string()).or(p.font),
                "font-size" => p.text_size = value::length(v).map(|n| (n * 0.75).round() as u32).or(p.text_size),
                _ => {}
            }
        }
        match out.parts.iter_mut().find(|q| q.part == kind) {
            Some(q) => *q = p,
            None => out.parts.push(p),
        }
    }
    out
}

thread_local! {
    static PLACED: RefCell<Vec<iterum_css::gtk::Placed>> = const { RefCell::new(vec![]) };
}

/// Every property in use with its place, for "Look inside".
pub(crate) fn placed<T>(f: impl FnOnce(&[iterum_css::gtk::Placed]) -> T) -> T {
    PLACED.with_borrow(|p| f(p))
}

/// Shows the CSS now and whenever it changes.
pub fn install(live: &Live) {
    let Some(display) = gdk::Display::default() else { return };
    let app = glib::prgname().map(|n| n.to_string());
    // A theme and a look stand right above our own styles, and the user above everything.
    let layers: Vec<(Origin, gtk::CssProvider)> = [
        (Origin::Theme, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2),
        (Origin::Look, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 3),
        (Origin::Css, gtk::STYLE_PROVIDER_PRIORITY_USER + 1),
    ]
    .into_iter()
    .map(|(o, priority)| {
        let p = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(&display, &p, priority);
        p.connect_parsing_error(|_, at, e| eprintln!("The CSS, {}: {e}", at.to_str()));
        (o, p)
    })
    .collect();
    let widgets = Rc::new(Widgets::default());
    widgets.clone().watch();
    let last: RefCell<Vec<Written>> = RefCell::default();
    let update = {
        let live = live.clone();
        move || {
            let look = theme::look(&live);
            let now: Vec<Written> = live.with(|c| layers.iter().map(|(o, _)| written(c, &look, *o, app.as_deref())).collect());
            if *last.borrow() == now {
                return;
            }
            for ((_, p), w) in layers.iter().zip(&now) {
                p.load_from_string(&w.css);
            }
            PLACED.set(now.iter().flat_map(|w| w.placed.clone()).collect());
            widgets.titles.replace(now.iter().flat_map(|w| w.titles.clone()).collect());
            // Each layer counts for itself, and the same number may have different classes there. Only the user's is taken.
            widgets.counted.replace(now.last().map(|w| w.counted.clone()).unwrap_or_default());
            widgets.set(now.iter().flat_map(|w| w.extra.clone()).collect());
            last.replace(now);
        }
    };
    update();
    let update = Rc::new(update);
    let again = update.clone();
    std::mem::forget(live.on_change(move |_| again()));
    let live = live.clone();
    glib::timeout_add_seconds_local(60, move || {
        live.follow_daylight();
        update();
        glib::ControlFlow::Continue
    });
}

// -- what style sheets of GTK can't say

/// One rule for widgets.
struct Place {
    path: Vec<(char, Compound)>,
    name: String,
    value: String,
}

/// What a widget was like before the CSS changed it, to go back to.
#[derive(Default)]
struct Before {
    visible: Cell<Option<bool>>,
    text: RefCell<Option<String>>,
    halign: Cell<Option<gtk::Align>>,
    valign: Cell<Option<gtk::Align>>,
    hexpand: Cell<Option<bool>>,
    vexpand: Cell<Option<bool>>,
    overflow: Cell<Option<gtk::Overflow>>,
    direction: Cell<Option<gtk::Orientation>>,
    tooltip: RefCell<Option<Option<glib::GString>>>,
    ellipsize: Cell<Option<pango::EllipsizeMode>>,
    wrap: Cell<Option<bool>>,
    justify: Cell<Option<gtk::Justification>>,
    cursor: RefCell<Option<Option<gdk::Cursor>>>,
    opacity: Cell<Option<f64>>,
    moved: Cell<bool>,
}

#[derive(Default)]
struct Widgets {
    /// Numbers of children that a rule asks for, and the class for each.
    counted: RefCell<Vec<(String, String)>>,
    /// Patterns for titles of windows, and the class a window gets when its title fits.
    titles: RefCell<Vec<(String, String)>>,
    places: RefCell<Vec<Place>>,
    /// Widgets that were changed. They are looked at again when the rules change.
    changed: RefCell<Vec<(glib::WeakRef<gtk::Widget>, Rc<Before>)>>,
}

impl Widgets {
    fn set(&self, mut all: Vec<Extra>) {
        // As in CSS: `!important`, then how exact it is, then what comes last.
        all.sort_by_key(|e| (e.important, e.weight));
        for (w, b) in self.changed.take() {
            if let Some(w) = w.upgrade() {
                back(&w, &b, &[]);
            }
        }
        self.places.replace(all.into_iter().map(|e| Place { path: select::parts(&e.selector), name: e.name, value: e.value }).collect());
        for w in gtk::Window::list_toplevels() {
            if let Some(w) = w.downcast_ref::<gtk::Window>() {
                self.title(w);
            }
            self.look_at(&w);
            w.queue_resize();
        }
    }

    /// Which child of its parent it is, with those that the CSS hides: they only aren't there to be seen.
    fn number(&self, w: &gtk::Widget) {
        let counted = self.counted.borrow();
        let at = if counted.is_empty() { 0 } else { child_number(w) };
        for c in w.css_classes().iter().filter(|c| c.starts_with("it-nth-")) {
            if !counted.iter().any(|(t, k)| k == c && nth(t, at)) {
                w.remove_css_class(c);
            }
        }
        for (_, class) in counted.iter().filter(|(t, k)| nth(t, at) && !w.has_css_class(k)) {
            w.add_css_class(class);
        }
    }

    fn title(&self, w: &gtk::Window) {
        let title = w.title().unwrap_or_default();
        for c in w.css_classes().iter().filter(|c| c.starts_with("it-title-")) {
            w.remove_css_class(c);
        }
        for (_, class) in self.titles.borrow().iter().filter(|(p, _)| iterum_components::matches(p, &title)) {
            w.add_css_class(class);
        }
    }

    /// Programs make and change widgets all the time, and every change is followed by a picture. So each window is looked at
    /// right before it is drawn. Nothing is done while nothing moves, and nothing at all without such rules.
    fn watch(self: Rc<Self>) {
        let me = self.clone();
        let follow = move |w: &gtk::Window| {
            let titles = me.clone();
            titles.title(w);
            w.connect_title_notify(move |w| titles.title(w));
            let me = me.clone();
            w.connect_realize(move |w| {
                let Some(clock) = w.frame_clock() else { return };
                let (me, w) = (me.clone(), w.downgrade());
                clock.connect_update(move |_| {
                    if let Some(w) = w.upgrade().filter(|_| me.is_needed()) {
                        me.look_at(w.upcast_ref());
                    }
                });
            });
        };
        let windows = gtk::Window::toplevels();
        for i in 0..windows.n_items() {
            if let Some(w) = windows.item(i).and_downcast::<gtk::Window>() {
                follow(&w);
            }
        }
        windows.connect_items_changed(move |l, at, _, added| {
            for i in at..at + added {
                if let Some(w) = l.item(i).and_downcast::<gtk::Window>() {
                    follow(&w);
                }
            }
        });
    }

    fn look_at(&self, top: &gtk::Widget) {
        let places = self.places.borrow();
        let mut stack = vec![top.clone()];
        while let Some(w) = stack.pop() {
            self.number(&w);
            let mine: Vec<&Place> = places.iter().filter(|p| fits(&w, &p.path)).collect();
            self.apply(&w, &mine);
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                stack.push(c);
            }
        }
    }

    fn is_needed(&self) -> bool {
        !self.places.borrow().is_empty() || !self.counted.borrow().is_empty()
    }

    fn apply(&self, w: &gtk::Widget, rules: &[&Place]) {
        let known = self.changed.borrow().iter().find(|(k, _)| k.upgrade().as_ref() == Some(w)).map(|(_, b)| b.clone());
        if rules.is_empty() {
            if let Some(b) = known {
                back(w, &b, &[]);
                self.changed.borrow_mut().retain(|(k, _)| k.upgrade().is_some_and(|k| k != *w));
            }
            return;
        }
        let before = known.unwrap_or_else(|| {
            let b = Rc::new(Before::default());
            self.changed.borrow_mut().push((w.downgrade(), b.clone()));
            b
        });
        let names: Vec<&str> = rules.iter().map(|p| p.name.as_str()).collect();
        back(w, &before, &names);
        for p in rules {
            // The last one of a name is the one that counts.
            if rules.iter().rfind(|q| q.name == p.name).is_some_and(|q| std::ptr::eq(*q, *p)) {
                one(w, &before, &p.name, &p.value);
            }
        }
    }
}

/// The sign of a piece that the user's CSS hides.
const HIDDEN: &str = "it-hidden";

/// The how many-eth child of its parent something is, among those that can be seen and those that the CSS hides.
pub(crate) fn child_number(w: &gtk::Widget) -> i32 {
    let counts = |w: &gtk::Widget| w.is_visible() || w.has_css_class(HIDDEN);
    std::iter::successors(w.prev_sibling(), WidgetExt::prev_sibling).filter(counts).count() as i32 + 1
}

/// Keeps what was there once, and then sets something else if it isn't that already.
macro_rules! put {
    ($kept:expr, $now:expr, $new:expr, $set:expr) => {{
        let (now, new) = ($now, $new);
        if now != new {
            if $kept.get().is_none() {
                $kept.set(Some(now));
            }
            $set(new);
        }
    }};
}

fn align(text: &str) -> Option<gtk::Align> {
    Some(match text {
        "start" | "flex-start" | "left" | "top" => gtk::Align::Start,
        "end" | "flex-end" | "right" | "bottom" => gtk::Align::End,
        "center" => gtk::Align::Center,
        "stretch" | "normal" | "justify" => gtk::Align::Fill,
        "baseline" => gtk::Align::BaselineFill,
        _ => return None,
    })
}

fn one(w: &gtk::Widget, b: &Before, name: &str, text: &str) {
    let label = || w.downcast_ref::<gtk::Label>();
    match name {
        // Anything but `none` is as it is: a box is always in one line, and which way is `flex-direction`.
        "display" if text == "none" => put!(b.visible, w.is_visible(), false, |v| {
            w.add_css_class(HIDDEN);
            w.set_visible(v);
        }),
        "visibility" if text == "hidden" => put!(b.opacity, w.opacity(), 0.0, |v| w.set_opacity(v)),
        "justify-self" => put!(b.halign, w.halign(), align(text).unwrap_or(w.halign()), |v| w.set_halign(v)),
        "align-self" => put!(b.valign, w.valign(), align(text).unwrap_or(w.valign()), |v| w.set_valign(v)),
        // Everything in a box together, at one side of it.
        "justify-content" | "align-content" => {
            put!(b.halign, w.halign(), align(text).unwrap_or(w.halign()), |v| w.set_halign(v));
        }
        "align-items" => {
            if let Some(a) = align(text) {
                let mut child = w.first_child();
                while let Some(c) = child {
                    if c.valign() != a {
                        c.set_valign(a);
                    }
                    child = c.next_sibling();
                }
            }
        }
        "flex" | "flex-grow" => {
            let grow = value::split(text, ' ').first().and_then(|n| n.parse::<f64>().ok()).is_some_and(|n| n > 0.0);
            let upright = w.parent().and_downcast::<gtk::Box>().is_some_and(|p| p.orientation() == gtk::Orientation::Vertical);
            if upright {
                put!(b.vexpand, w.vexpands(), grow, |v| w.set_vexpand(v));
            } else {
                put!(b.hexpand, w.hexpands(), grow, |v| w.set_hexpand(v));
            }
        }
        "flex-direction" => {
            if let Some(o) = w.dynamic_cast_ref::<gtk::Orientable>() {
                let want = if text.starts_with("column") { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
                put!(b.direction, o.orientation(), want, |v| o.set_orientation(v));
            }
        }
        "order" => {
            if let (Ok(n), Some(p)) = (text.parse::<i32>(), w.parent().and_downcast::<gtk::Box>()) {
                reorder(&p, w, n, b);
            }
        }
        "overflow" => {
            let want = if text == "visible" { gtk::Overflow::Visible } else { gtk::Overflow::Hidden };
            put!(b.overflow, w.overflow(), want, |v| w.set_overflow(v));
        }
        "cursor" => {
            if b.cursor.borrow().is_none() {
                b.cursor.replace(Some(w.cursor()));
                w.set_cursor_from_name(Some(text));
            }
        }
        "tooltip" => {
            let want = text.trim_matches(['"', '\'']);
            if w.tooltip_text().as_deref().unwrap_or_default() != want {
                if b.tooltip.borrow().is_none() {
                    b.tooltip.replace(Some(w.tooltip_text()));
                }
                w.set_tooltip_text(Some(want).filter(|t| !t.is_empty() && *t != "none"));
            }
        }
        "content" => {
            if let Some(l) = label() {
                let want = text.trim_matches(['"', '\'']);
                // What the program writes later is what comes back one day, and not what was there first.
                if l.text() != want {
                    b.text.replace(Some(l.text().into()));
                    l.set_text(want);
                }
            }
        }
        "text-align" => {
            if let Some(l) = label() {
                let (x, j) = match text {
                    "center" => (0.5, gtk::Justification::Center),
                    "right" | "end" => (1.0, gtk::Justification::Right),
                    _ => (0.0, gtk::Justification::Left),
                };
                l.set_xalign(x);
                put!(b.justify, l.justify(), j, |v| l.set_justify(v));
            }
        }
        "text-overflow" => {
            if let Some(l) = label() {
                let want = if text == "clip" { pango::EllipsizeMode::None } else { pango::EllipsizeMode::End };
                put!(b.ellipsize, l.ellipsize(), want, |v| l.set_ellipsize(v));
            }
        }
        "white-space" => {
            if let Some(l) = label() {
                put!(b.wrap, l.wraps(), !matches!(text, "nowrap" | "pre"), |v| l.set_wrap(v));
            }
        }
        _ => {}
    }
}

/// Puts a widget where its number says. Those without a number are 0 and stay in the order the program gave them.
fn reorder(parent: &gtk::Box, w: &gtk::Widget, n: i32, b: &Before) {
    // The number is kept as a class of the widget, which goes away together with it.
    const SIGN: &str = "it-order:";
    let of = |w: &gtk::Widget| w.css_classes().iter().find_map(|c| c.strip_prefix(SIGN)?.parse::<i32>().ok()).unwrap_or(0);
    if of(w) != n {
        w.remove_css_class(&format!("{SIGN}{}", of(w)));
        if n != 0 {
            w.add_css_class(&format!("{SIGN}{n}"));
        }
    }
    b.moved.set(n != 0);
    let mut children = vec![];
    let mut child = parent.first_child();
    while let Some(c) = child {
        child = c.next_sibling();
        children.push(c);
    }
    let mut sorted = children.clone();
    sorted.sort_by_key(of);
    if sorted != children {
        let mut after: Option<gtk::Widget> = None;
        for c in sorted {
            parent.reorder_child_after(&c, after.as_ref());
            after = Some(c);
        }
    }
}

/// Gives back what was there before, except for what still has a rule.
fn back(w: &gtk::Widget, b: &Before, still: &[&str]) {
    let gone = |names: &[&str]| !names.iter().any(|n| still.contains(n));
    macro_rules! give {
        ($names:expr, $kept:expr, $set:expr) => {
            if gone($names)
                && let Some(v) = $kept.take()
            {
                $set(v);
            }
        };
    }
    give!(&["display"], b.visible, |v| {
        w.remove_css_class(HIDDEN);
        w.set_visible(v);
    });
    give!(&["visibility"], b.opacity, |v| w.set_opacity(v));
    give!(&["justify-self", "justify-content", "align-content"], b.halign, |v| w.set_halign(v));
    give!(&["align-self"], b.valign, |v| w.set_valign(v));
    give!(&["flex", "flex-grow"], b.hexpand, |v| w.set_hexpand(v));
    give!(&["flex", "flex-grow"], b.vexpand, |v| w.set_vexpand(v));
    give!(&["overflow"], b.overflow, |v| w.set_overflow(v));
    give!(&["cursor"], b.cursor, |v: Option<gdk::Cursor>| w.set_cursor(v.as_ref()));
    give!(&["tooltip"], b.tooltip, |v: Option<glib::GString>| w.set_tooltip_text(v.as_deref()));
    if let Some(o) = w.dynamic_cast_ref::<gtk::Orientable>() {
        give!(&["flex-direction"], b.direction, |v| o.set_orientation(v));
    }
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        give!(&["content"], b.text, |v: String| l.set_text(&v));
        give!(&["text-align"], b.justify, |v| l.set_justify(v));
        give!(&["text-overflow"], b.ellipsize, |v| l.set_ellipsize(v));
        give!(&["white-space"], b.wrap, |v| l.set_wrap(v));
    }
    if gone(&["order"]) && b.moved.get() {
        if let Some(p) = w.parent().and_downcast::<gtk::Box>() {
            reorder(&p, w, 0, b);
        }
        b.moved.set(false);
    }
}

/// Whether a widget is what a selector means.
pub fn fits(w: &gtk::Widget, path: &[(char, Compound)]) -> bool {
    let Some(((between, c), rest)) = path.split_last() else { return true };
    if !is(w, c) {
        return false;
    }
    if rest.is_empty() {
        return true;
    }
    match between {
        '>' => w.parent().is_some_and(|p| fits(&p, rest)),
        '+' => w.prev_sibling().is_some_and(|p| fits(&p, rest)),
        '~' => std::iter::successors(w.prev_sibling(), WidgetExt::prev_sibling).any(|p| fits(&p, rest)),
        _ => std::iter::successors(w.parent(), WidgetExt::parent).any(|p| fits(&p, rest)),
    }
}

fn is(w: &gtk::Widget, c: &Compound) -> bool {
    (c.kind.is_empty() || w.css_name() == c.kind)
        && (c.id.is_empty() || w.widget_name() == c.id)
        && c.classes.iter().all(|k| w.has_css_class(k))
        && c.states.iter().all(|s| state(w, s))
}

fn state(w: &gtk::Widget, s: &str) -> bool {
    use gtk::StateFlags as F;
    let (name, inside) =
        s.trim_start_matches(':').strip_suffix(')').and_then(|t| t.split_once('(')).unwrap_or((s.trim_start_matches(':'), ""));
    let has = |f: F| w.state_flags().contains(f);
    // Counted among those that can be seen, as GTK does.
    let place = |back: bool| {
        let next = |w: &gtk::Widget| if back { w.next_sibling() } else { w.prev_sibling() };
        std::iter::successors(next(w), next).filter(WidgetExt::is_visible).count() as i32 + 1
    };
    match name {
        "hover" => has(F::PRELIGHT),
        "active" => has(F::ACTIVE),
        "focus" => has(F::FOCUSED),
        "focus-visible" => has(F::FOCUS_VISIBLE),
        "focus-within" => has(F::FOCUS_WITHIN),
        "disabled" => has(F::INSENSITIVE),
        "checked" => has(F::CHECKED),
        "indeterminate" => has(F::INCONSISTENT),
        "selected" => has(F::SELECTED),
        "backdrop" => has(F::BACKDROP),
        "link" => has(F::LINK),
        "visited" => has(F::VISITED),
        "root" => w.parent().is_none(),
        "first-child" => place(false) == 1,
        "last-child" => place(true) == 1,
        "only-child" => place(false) == 1 && place(true) == 1,
        "nth-child" => nth(inside, child_number(w)),
        "nth-last-child" => nth(inside, place(true)),
        "not" => !value::split(inside, ',').iter().any(|t| fits(w, &select::parts(t))),
        _ => false,
    }
}

/// `2`, `odd`, `even` and `3n + 1`.
fn nth(text: &str, at: i32) -> bool {
    let t = text.replace(' ', "");
    let (every, from) = match t.as_str() {
        "odd" => (2, 1),
        "even" => (2, 0),
        t => match t.split_once('n') {
            Some((a, b)) => {
                let a = match a {
                    "" | "+" => 1,
                    "-" => -1,
                    a => a.parse().unwrap_or(0),
                };
                (a, if b.is_empty() { 0 } else { b.parse().unwrap_or(i32::MAX) })
            }
            None => (0, t.parse().unwrap_or(-1)),
        },
    };
    let steps = at - from;
    if every == 0 { steps == 0 } else { steps % every == 0 && steps / every >= 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counting_children() {
        let all = |t: &str| (1..=8).filter(|n| nth(t, *n)).collect::<Vec<_>>();
        assert_eq!(all("2"), [2]);
        assert_eq!(all("odd"), [1, 3, 5, 7]);
        assert_eq!(all("3n + 1"), [1, 4, 7]);
        assert_eq!(all("-n+3"), [1, 2, 3]);
        assert_eq!(all("n"), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(all("x"), [0; 0]);
    }

    #[test]
    fn every_variable_has_a_value() {
        let theme = iterum_components::Theme { accent: "#F2B01E".into(), ..Default::default() };
        let palette = iterum_components::palette::palette(&Default::default(), true, |_| None);
        let look = Look { theme, palette, dark: true, parts: Default::default(), own: vec![] };
        let colors = theme::colors(&look);
        for (n, _) in names::VARIABLES {
            assert!(variable(&look, &colors, n).is_some_and(|v| !v.is_empty()), "{n}");
        }
        assert_eq!(variable(&look, &colors, "other"), None);
    }
}
