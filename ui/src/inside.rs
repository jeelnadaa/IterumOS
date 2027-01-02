// SPDX-License-Identifier: GPL-3.0-or-later
//! "Look inside" (SPEC section 5.11): point at anything, and learn what it is called in CSS and why it looks as it does.
//!
//! Each of our programs knows its own widgets, so each of them does the pointing in its windows. A file in the folder of
//! the session says that it is switched on. What was clicked on is written into another one, and the desktop shows it.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*};
use iterum_css::gtk::{Placed, selector};
use iterum_css::{names, select};
use serde::{Deserialize, Serialize};

use crate::own_css::fits;

/// A line of CSS about a piece.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub name: String,
    pub value: String,
    pub file: PathBuf,
    pub line: usize,
    /// Nothing stronger says something else.
    pub counts: bool,
}

/// One piece: what was clicked on, or something it is in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    /// Its shortest name in CSS.
    pub selector: String,
    /// The name that only this one has.
    pub only: String,
    pub help: String,
    /// The part of the desktop whose settings belong to it.
    pub settings: String,
    pub size: (i32, i32),
    pub color: String,
    pub font: String,
    /// The words on it, when it is nothing but words.
    pub text: Option<String>,
    pub said: Vec<Said>,
}

/// What was clicked on, and everything around it from the inside out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// The name of the program in CSS. Empty for the desktop.
    pub app: String,
    pub pieces: Vec<Piece>,
}

fn folder() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// As long as it exists, pointing is on.
pub fn switch() -> PathBuf {
    folder().join("iterum-inside")
}

/// What was clicked on last.
pub fn seen() -> PathBuf {
    folder().join("iterum-inside-seen")
}

const HERE: &str = "it-inside-here";
const CSS: &str =
    ".it-inside-here { outline: 2px solid #18B7A6; outline-offset: -2px; box-shadow: inset 0 0 0 999px alpha(#18B7A6, 0.16); }";

/// A name of ours, the whole of it in CSS, and what it is for GTK.
type Known = (&'static names::Name, String, Vec<(char, select::Compound)>);

thread_local! {
    static ON: RefCell<Option<Rc<Pointing>>> = const { RefCell::new(None) };
    /// Every name of ours in the words of GTK, the most exact first.
    static NAMES: Vec<Known> = {
        let mut all = vec![];
        for n in names::all() {
            for inside in n.inside.split(' ') {
                let full = if inside.is_empty() { n.name.to_string() } else { format!("{inside} {}", n.name) };
                for g in selector(&full, None).unwrap_or_default() {
                    all.push((n, full.clone(), select::parts(&g)));
                }
            }
        }
        // The panel in general says less than which one it is.
        all.sort_by_key(|(n, _, p)| (n.name == ".panel", std::cmp::Reverse(select::weight(&select::join(p))), std::cmp::Reverse(p.len())));
        all
    };
}

/// Follows the switch for as long as the program runs.
pub fn install() {
    let Some(display) = gdk::Display::default() else { return };
    let p = gtk::CssProvider::new();
    p.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_USER + 2);
    let Ok(m) = gio::File::for_path(switch()).monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) else { return };
    m.connect_changed(|_, _, _, _| set(switch().exists()));
    std::mem::forget(m);
    set(switch().exists());
}

fn set(on: bool) {
    let now = ON.with_borrow(Option::is_some);
    if on && !now {
        let p = Rc::new(Pointing::default());
        p.clone().begin();
        ON.set(Some(p));
    } else if !on && let Some(p) = ON.take() {
        p.end();
    }
}

type Added = (gtk::Window, Vec<gtk::EventController>);

#[derive(Default)]
struct Pointing {
    windows: RefCell<Vec<Added>>,
    here: RefCell<Option<gtk::Widget>>,
    new: RefCell<Option<(gio::ListModel, glib::SignalHandlerId)>>,
}

impl Pointing {
    fn begin(self: Rc<Self>) {
        let all = gtk::Window::toplevels();
        for i in 0..all.n_items() {
            if let Some(w) = all.item(i).and_downcast::<gtk::Window>() {
                self.watch(&w);
            }
        }
        let weak = Rc::downgrade(&self);
        let id = all.connect_items_changed(move |l, at, _, added| {
            let Some(me) = weak.upgrade() else { return };
            for i in at..at + added {
                if let Some(w) = l.item(i).and_downcast::<gtk::Window>() {
                    me.watch(&w);
                }
            }
        });
        self.new.replace(Some((all, id)));
    }

    fn watch(self: &Rc<Self>, w: &gtk::Window) {
        if self.windows.borrow().iter().any(|(k, _)| k == w) {
            return;
        }
        let motion = gtk::EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (weak, win) = (Rc::downgrade(self), w.downgrade());
        motion.connect_motion(move |_, x, y| {
            if let (Some(me), Some(w)) = (weak.upgrade(), win.upgrade()) {
                me.point(at(&w, x, y));
            }
        });
        let weak = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            if let Some(me) = weak.upgrade() {
                me.point(None);
            }
        });
        let click = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        let win = w.downgrade();
        click.connect_pressed(move |g, _, x, y| {
            let Some(win) = win.upgrade().filter(|w| !answers(w)) else { return };
            // The click is for us. Nothing below it shall be pressed.
            g.set_state(gtk::EventSequenceState::Claimed);
            if let Some(w) = at(&win, x, y) {
                tell(&w);
            }
        });
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(|_, k, _, _| {
            if k == gdk::Key::Escape {
                let _ = std::fs::remove_file(switch());
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        let all: Vec<gtk::EventController> = vec![motion.upcast(), click.upcast(), keys.upcast()];
        for c in &all {
            w.add_controller(c.clone());
        }
        self.windows.borrow_mut().push((w.clone(), all));
    }

    fn point(&self, w: Option<gtk::Widget>) {
        if *self.here.borrow() == w {
            return;
        }
        if let Some(old) = self.here.take() {
            old.remove_css_class(HERE);
        }
        if let Some(w) = &w {
            w.add_css_class(HERE);
        }
        self.here.replace(w);
    }

    fn end(&self) {
        self.point(None);
        for (w, all) in self.windows.take() {
            for c in all {
                w.remove_controller(&c);
            }
        }
        if let Some((l, id)) = self.new.take() {
            l.disconnect(id);
        }
    }
}

/// The window that shows the answer isn't looked into. It gets its sign only after it was made, so this is asked each time.
fn answers(w: &gtk::Window) -> bool {
    w.has_css_class("layer-inside")
}

fn at(w: &gtk::Window, x: f64, y: f64) -> Option<gtk::Widget> {
    if answers(w) {
        return None;
    }
    w.pick(x, y, gtk::PickFlags::INSENSITIVE | gtk::PickFlags::NON_TARGETABLE).filter(|p| p != w.upcast_ref::<gtk::Widget>())
}

/// The name of this program in CSS.
fn app() -> String {
    let name = glib::prgname().unwrap_or_default();
    match name.as_str() {
        n if n.contains("Shell") || n.contains("shell") || n.contains("Lock") => String::new(),
        n => n.rsplit('.').next().unwrap_or(n).to_lowercase(),
    }
}

/// What a widget is called: our name for it, or what GTK calls it.
fn name_of(w: &gtk::Widget) -> (String, &'static str, &'static str) {
    let find = |w: &gtk::Widget| NAMES.with(|all| all.iter().find(|(_, _, p)| fits(w, p)).map(|(n, full, _)| (*n, full.clone())));
    let everywhere = |n: &names::Name| n.inside.is_empty() && !names::is_part(n);
    let (own, help, settings) = match find(w) {
        Some((n, full)) if !everywhere(n) => return (full, n.help, n.settings),
        Some((n, full)) => (full, n.help, n.settings),
        None => (plain(w), "", ""),
    };
    // A button is a button everywhere. On the desktop it is the one in this part.
    let around = std::iter::successors(w.parent(), WidgetExt::parent).filter_map(|p| find(&p)).find(|(n, _)| !everywhere(n));
    match around {
        Some((_, full)) => (format!("{full} {own}"), help, settings),
        None => (own, help, settings),
    }
}

/// The element and its classes, without those that are only signs between us.
fn plain(w: &gtk::Widget) -> String {
    const SIGNS: [&str; 8] = ["horizontal", "vertical", "iterum", "bare", "background", "text-button", "image-button", HERE];
    let classes: String = w
        .css_classes()
        .iter()
        .filter(|c| !SIGNS.contains(&c.as_str()) && !c.starts_with("it-") && !c.starts_with("layer-"))
        .map(|c| format!(".{c}"))
        .collect();
    format!("{}{classes}", w.css_name())
}

fn place(w: &gtk::Widget) -> i32 {
    crate::own_css::child_number(w)
}

/// Whether a selector means this widget and no other one of its window.
fn means_only(top: &gtk::Widget, w: &gtk::Widget, text: &str) -> bool {
    let app = glib::prgname();
    let paths: Vec<_> = selector(text, app.as_deref()).unwrap_or_default().iter().map(|g| select::parts(g)).collect();
    let is = |w: &gtk::Widget| paths.iter().any(|p| fits(w, p));
    if !is(w) {
        return false;
    }
    let mut stack = vec![top.clone()];
    while let Some(x) = stack.pop() {
        if x != *w && is(&x) {
            return false;
        }
        stack.extend(std::iter::successors(x.first_child(), WidgetExt::next_sibling));
    }
    true
}

/// A name that only this widget of its window has.
fn only(w: &gtk::Widget, front: &str) -> String {
    let Some(top) = w.root().map(|r| r.upcast::<gtk::Widget>()) else { return String::new() };
    let whole = |s: &str| if front.is_empty() { s.to_string() } else { format!("{front} {s}") };
    let good = |s: &str| means_only(&top, w, &whole(s));
    let short = name_of(w).0;
    if good(&short) {
        return whole(&short);
    }
    // A class that nobody beside it has says more than a number, and stays right when something is added.
    for c in w.css_classes().iter().filter(|c| !c.starts_with("it-") && !short.ends_with(&format!(".{c}"))) {
        let named = format!("{short}.{c}");
        if good(&named) {
            return whole(&named);
        }
    }
    // From here upwards: the how many-eth it is of what it is in, until there is something with a name.
    let step = |w: &gtk::Widget| format!("{}:nth-child({})", w.css_name(), place(w));
    let mut path = step(w);
    for p in std::iter::successors(w.parent(), WidgetExt::parent).take_while(|p| *p != top) {
        let (name, help, _) = name_of(&p);
        if !help.is_empty() && good(&format!("{name} > {path}")) {
            return whole(&format!("{name} > {path}"));
        }
        path = format!("{} > {path}", step(&p));
    }
    whole(&path)
}

fn said(w: &gtk::Widget, placed: &[Placed]) -> Vec<Said> {
    let mut mine: Vec<&Placed> = placed.iter().filter(|p| fits(w, &select::parts(&p.selector))).collect();
    mine.sort_by_key(|p| (p.important, p.weight));
    let counts = |i: usize| !mine[i + 1..].iter().any(|q| q.name == mine[i].name);
    let mut out: Vec<Said> = (0..mine.len())
        .map(|i| Said {
            name: mine[i].name.clone(),
            value: mine[i].value.clone(),
            file: mine[i].file.clone(),
            line: mine[i].line,
            counts: counts(i),
        })
        .collect();
    out.reverse();
    out
}

/// Everything about a widget and what it is in.
pub fn describe(w: &gtk::Widget, placed: &[Placed]) -> Seen {
    let app = app();
    let front = if app.is_empty() { String::new() } else { format!("app.{app}") };
    let mut pieces: Vec<Piece> = vec![];
    for p in std::iter::successors(Some(w.clone()), WidgetExt::parent) {
        // Boxes that only hold something, and have no name for it, are passed over.
        let (name, help, settings) = name_of(&p);
        if !pieces.is_empty()
            && help.is_empty()
            && matches!(
                name.rsplit(' ').next().unwrap_or_default(),
                "box" | "overlay" | "widget" | "stack" | "revealer" | "viewport" | "grid" | "fixed"
            )
        {
            continue;
        }
        if p.is::<gtk::Window>() && help.is_empty() {
            break;
        }
        let c = p.color();
        let v = |x: f32| (x * 255.0).round() as u8;
        let piece = Piece {
            selector: if front.is_empty() { name.clone() } else { format!("{front} {name}") },
            only: only(&p, &front),
            help: help.into(),
            settings: settings.into(),
            size: (p.width(), p.height()),
            color: format!("#{:02X}{:02X}{:02X}", v(c.red()), v(c.green()), v(c.blue())),
            font: p.pango_context().font_description().map(|f| f.to_str().to_string()).unwrap_or_default(),
            text: p.downcast_ref::<gtk::Label>().map(|l| l.text().into()),
            said: said(&p, placed),
        };
        if pieces.last().is_none_or(|l| l.selector != piece.selector) {
            pieces.push(piece);
        }
        if pieces.len() >= 8 {
            break;
        }
    }
    Seen { app, pieces }
}

fn tell(w: &gtk::Widget) {
    let found = crate::own_css::placed(|p| describe(w, p));
    let Ok(text) = serde_json::to_string(&found) else { return };
    // In one step, so that nobody reads half of it.
    let new = seen().with_extension("new");
    if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, seen())) {
        eprintln!("What was pointed at can't be told: {e}");
    }
}
