// SPDX-License-Identifier: GPL-3.0-or-later
//! What Kuroko draws on top of the screen (SPEC section 14): its companion, a frame around the window it works in, shapes
//! with words, and numbers. The mouse goes through all of it.
//!
//! It is a layer of its own that exists only while there is something on it. Everything is drawn from paths, so the
//! graphics card does the work, and only while something moves.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::graphene::{Point, Rect};
use gtk::{gdk, glib, gsk, pango, prelude::*, subclass::prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::{Kuroko, Theme};
use iterum_kuroko::draw::{self, Area, Drawing, Shape};

use crate::{panel, shell};

/// How long a shape takes to draw itself, and everything to fade.
const DRAWS: f64 = 380.0;
const FADES: f64 = 220.0;
/// A flight across the whole screen. Short ones are quicker.
const FLIES: f64 = 420.0;

#[derive(Clone)]
struct Mark {
    d: Drawing,
    since: i64,
    color: gdk::RGBA,
}

#[derive(Clone, Copy, Default)]
struct Flight {
    from: (f64, f64),
    to: (f64, f64),
    since: i64,
    takes: f64,
}

#[derive(Default)]
pub struct Inner {
    marks: RefCell<Vec<Mark>>,
    numbers: RefCell<Option<(u64, Vec<Area>)>>,
    flight: Cell<Option<Flight>>,
    /// The window that is worked in.
    frame: Cell<Option<u64>>,
    /// Since when everything fades.
    gone: Cell<Option<i64>>,
    /// The corner of the screen it lies on.
    corner: Cell<(f64, f64)>,
    ticks: Cell<bool>,
}

#[glib::object_subclass]
impl ObjectSubclass for Inner {
    const NAME: &'static str = "IterumDrawing";
    type Type = Canvas;
    type ParentType = gtk::Widget;
}

impl ObjectImpl for Inner {}

impl WidgetImpl for Inner {
    fn snapshot(&self, s: &gtk::Snapshot) {
        self.obj().draw(s);
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<Inner>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// Quick at first and gentle at the end.
fn ease(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn now() -> i64 {
    glib::monotonic_time()
}

fn still() -> bool {
    shell().live.get::<Theme>().reduce_motion
}

fn rgba(text: &str, widget: &impl IsA<gtk::Widget>) -> gdk::RGBA {
    if let Some((r, g, b)) = draw::color(text) {
        return gdk::RGBA::new(r, g, b, 1.0);
    }
    #[allow(deprecated)]
    widget.style_context().lookup_color("it_accent").unwrap_or(gdk::RGBA::new(0.95, 0.7, 0.12, 1.0))
}

/// Dark words on a light colour, and light ones on a dark one.
fn on(c: &gdk::RGBA) -> gdk::RGBA {
    let light = 0.299 * c.red() + 0.587 * c.green() + 0.114 * c.blue();
    if light > 0.6 { gdk::RGBA::new(0.05, 0.06, 0.08, 1.0) } else { gdk::RGBA::WHITE }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x as f32, y as f32, w as f32, h as f32)
}

/// The first part of a path, for shapes that draw themselves.
fn part(path: &gsk::Path, share: f64) -> Option<gsk::Path> {
    if share >= 1.0 {
        return Some(path.clone());
    }
    let m = gsk::PathMeasure::new(path);
    let b = gsk::PathBuilder::new();
    b.add_segment(path, &path.start_point()?, &m.point(m.length() * share as f32)?);
    Some(b.to_path())
}

/// An ellipse around it, a little larger and not quite closed at the start, as a pen does it.
fn around(a: Area) -> gsk::Path {
    let (cx, cy) = a.middle();
    let (rx, ry) = ((a.2 / 2.0 * 1.22 + 10.0), (a.3 / 2.0 * 1.3 + 10.0));
    let b = gsk::PathBuilder::new();
    let at = |t: f64, k: f64| ((cx + rx * k * t.cos()) as f32, (cy + ry * k * t.sin()) as f32);
    let (begin, turns) = (-2.2, std::f64::consts::TAU * 1.04);
    let steps = 48;
    let (x, y) = at(begin, 1.04);
    b.move_to(x, y);
    for i in 1..=steps {
        let t = f64::from(i) / f64::from(steps);
        let (x, y) = at(begin + turns * t, 1.04 - 0.05 * t);
        b.line_to(x, y);
    }
    b.to_path()
}

/// Where an arrow begins if nobody says it: on the side with the most room.
fn from_where(a: Area, (w, h): (f64, f64)) -> (f64, f64) {
    const LONG: f64 = 130.0;
    let (cx, cy) = a.middle();
    let sides = [(a.0, -1.0, 0.35), (w - a.0 - a.2, 1.0, 0.35)];
    let (_, dir, rise) = sides.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 1.0, 0.35));
    let up = if cy > h / 2.0 { -1.0 } else { 1.0 };
    (cx + dir * (a.2 / 2.0 + LONG), cy + up * (a.3 / 2.0 + LONG * rise))
}

/// From a point to the edge of an area, with a little air in between.
fn arrow(from: (f64, f64), a: Area) -> (gsk::Path, gsk::Path) {
    let (cx, cy) = a.middle();
    let (dx, dy) = (from.0 - cx, from.1 - cy);
    let far = dx.hypot(dy).max(1.0);
    let edge = ((a.2 / 2.0 + 8.0) / (dx.abs() / far).max(1e-6)).min((a.3 / 2.0 + 8.0) / (dy.abs() / far).max(1e-6)).min(far * 0.8);
    let tip = (cx + dx / far * edge, cy + dy / far * edge);
    // Bent a little, so that it doesn't look like a part of the program.
    let (mx, my) = ((from.0 + tip.0) / 2.0 - dy / far * 22.0, (from.1 + tip.1) / 2.0 + dx / far * 22.0);
    let b = gsk::PathBuilder::new();
    b.move_to(from.0 as f32, from.1 as f32);
    b.quad_to(mx as f32, my as f32, tip.0 as f32, tip.1 as f32);
    let (ax, ay) = (tip.0 - mx, tip.1 - my);
    let long = ax.hypot(ay).max(1.0);
    let (ux, uy) = (ax / long * 16.0, ay / long * 16.0);
    let head = gsk::PathBuilder::new();
    head.move_to((tip.0 - ux - uy * 0.62) as f32, (tip.1 - uy + ux * 0.62) as f32);
    head.line_to(tip.0 as f32, tip.1 as f32);
    head.line_to((tip.0 - ux + uy * 0.62) as f32, (tip.1 - uy - ux * 0.62) as f32);
    (b.to_path(), head.to_path())
}

impl Canvas {
    fn new() -> Self {
        glib::Object::new()
    }

    /// Where the program of a window draws, on this layer.
    fn corner_of(&self, window: u64) -> Option<(f64, f64, f64, f64)> {
        let all = shell();
        let state = all.desk.state();
        let w = state.windows.iter().find(|w| w.id == window && w.visible)?;
        let (ox, oy) = self.imp().corner.get();
        let (x, y) = (f64::from(w.x + w.content.0) - ox, f64::from(w.y + w.content.1) - oy);
        Some((x, y, f64::from(w.width - 2 * w.content.0), f64::from(w.height - w.content.1 - w.content.0)))
    }

    /// Draws again as long as something moves.
    fn run(&self) {
        self.queue_draw();
        if self.imp().ticks.replace(true) {
            return;
        }
        self.add_tick_callback(|me, _| {
            me.queue_draw();
            if me.moves() {
                return glib::ControlFlow::Continue;
            }
            me.imp().ticks.set(false);
            if me.imp().gone.get().is_some() {
                leave();
            }
            glib::ControlFlow::Break
        });
    }

    fn moves(&self) -> bool {
        let me = self.imp();
        let t = now();
        let young = |since: i64, ms: f64| (t - since) as f64 / 1000.0 <= ms;
        me.marks.borrow().iter().any(|m| young(m.since, DRAWS))
            || me.flight.get().is_some_and(|f| young(f.since, f.takes))
            || me.gone.get().is_some_and(|g| young(g, FADES))
    }

    fn draw(&self, s: &gtk::Snapshot) {
        let me = self.imp();
        let t = now();
        let share = |since: i64, ms: f64| if still() { 1.0 } else { ease((t - since) as f64 / 1000.0 / ms) };
        let fade = me.gone.get().map_or(1.0, |g| 1.0 - share(g, FADES));
        s.push_opacity(fade);
        let pen = gsk::Stroke::builder(4.0).line_cap(gsk::LineCap::Round).line_join(gsk::LineJoin::Round).build();
        // A dark line below it, so that each colour can be seen on each background.
        let under = gsk::Stroke::builder(7.0).line_cap(gsk::LineCap::Round).line_join(gsk::LineJoin::Round).build();
        let shade = gdk::RGBA::new(0.0, 0.0, 0.0, 0.28);
        let accent = rgba(&shell().live.get::<Kuroko>().color, self);

        if let Some((x, y, w, h)) = me.frame.get().and_then(|id| self.corner_of(id)) {
            let b = gsk::PathBuilder::new();
            b.add_rounded_rect(&gsk::RoundedRect::from_rect(rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0), 12.0));
            s.append_stroke(&b.to_path(), &gsk::Stroke::new(3.0), &accent);
        }
        for m in me.marks.borrow().iter() {
            let Some((ox, oy, w, h)) = self.corner_of(m.d.window) else { continue };
            s.save();
            s.translate(&Point::new(ox as f32, oy as f32));
            let done = share(m.since, DRAWS);
            let a = m.d.area;
            let line = |p: &gsk::Path| {
                if let Some(p) = part(p, done) {
                    s.append_stroke(&p, &under, &shade);
                    s.append_stroke(&p, &pen, &m.color);
                }
            };
            let mut words = Area(a.0, a.1 + a.3 + 14.0, a.2, 0.0);
            match m.d.shape {
                Shape::Circle => {
                    line(&around(a));
                    words.1 += a.3 * 0.15 + 8.0;
                }
                Shape::Box => {
                    let b = gsk::PathBuilder::new();
                    b.add_rounded_rect(&gsk::RoundedRect::from_rect(rect(a.0 - 6.0, a.1 - 6.0, a.2 + 12.0, a.3 + 12.0), 8.0));
                    line(&b.to_path());
                }
                Shape::Highlight => {
                    let b = gsk::PathBuilder::new();
                    b.add_rounded_rect(&gsk::RoundedRect::from_rect(rect(a.0 - 3.0, a.1 - 3.0, (a.2 + 6.0) * done, a.3 + 6.0), 5.0));
                    s.append_fill(&b.to_path(), gsk::FillRule::Winding, &m.color.with_alpha(0.36));
                }
                Shape::Arrow => {
                    let from = m.d.points.first().copied().unwrap_or_else(|| from_where(a, (w, h)));
                    let (shaft, head) = arrow(from, a);
                    line(&shaft);
                    if done >= 0.95 {
                        s.append_stroke(&head, &under, &shade);
                        s.append_stroke(&head, &pen, &m.color);
                    }
                    // At its tail, where it covers nothing it points at.
                    words = Area(from.0 - 40.0, from.1 + if from.1 < a.1 { -44.0 } else { 10.0 }, 80.0, 0.0);
                }
                Shape::Line => {
                    let b = gsk::PathBuilder::new();
                    let points =
                        if m.d.points.is_empty() { vec![(a.0, a.1 + a.3 + 3.0), (a.0 + a.2, a.1 + a.3 + 3.0)] } else { m.d.points.clone() };
                    for (i, (x, y)) in points.iter().enumerate() {
                        if i == 0 { b.move_to(*x as f32, *y as f32) } else { b.line_to(*x as f32, *y as f32) }
                    }
                    line(&b.to_path());
                }
                Shape::Words => words = a,
            }
            if !m.d.text.trim().is_empty() {
                self.label(s, &m.d.text, &m.color, words, (w, h), done);
            }
            s.restore();
        }
        if let Some((window, areas)) = &*me.numbers.borrow()
            && let Some((ox, oy, ..)) = self.corner_of(*window)
        {
            for (i, a) in areas.iter().enumerate() {
                self.number(s, i + 1, (ox + a.0, oy + a.1), a.3, &accent);
            }
        }
        if let Some(f) = me.flight.get() {
            let k = share(f.since, f.takes);
            let (x, y) = (f.from.0 + (f.to.0 - f.from.0) * k, f.from.1 + (f.to.1 - f.from.1) * k);
            // A tail that shortens as it arrives.
            if k < 1.0 {
                let back = (k - 0.35).max(0.0);
                let b = gsk::PathBuilder::new();
                b.move_to((f.from.0 + (f.to.0 - f.from.0) * back) as f32, (f.from.1 + (f.to.1 - f.from.1) * back) as f32);
                b.line_to(x as f32, y as f32);
                s.append_stroke(&b.to_path(), &pen, &accent.with_alpha(0.35));
            }
            self.companion(s, (x, y), &accent);
        }
        s.pop();
    }

    fn layout(&self, text: &str, size: i32, bold: bool) -> pango::Layout {
        let l = self.create_pango_layout(Some(text));
        let mut font = l.context().font_description().unwrap_or_default();
        font.set_absolute_size(f64::from(size * pango::SCALE));
        font.set_weight(if bold { pango::Weight::Bold } else { pango::Weight::Medium });
        l.set_font_description(Some(&font));
        l
    }

    /// Words on a small sheet, always inside of the window.
    fn label(&self, s: &gtk::Snapshot, text: &str, color: &gdk::RGBA, at: Area, (w, h): (f64, f64), share: f64) {
        let l = self.layout(text, 15, false);
        l.set_wrap(pango::WrapMode::WordChar);
        l.set_width((320.0f64.min((w - 40.0).max(60.0)) * f64::from(pango::SCALE)) as i32);
        let (lw, lh) = l.pixel_size();
        let (bw, bh) = (f64::from(lw) + 20.0, f64::from(lh) + 12.0);
        let x = (at.0 + at.2 / 2.0 - bw / 2.0).clamp(6.0, (w - bw - 6.0).max(6.0));
        let mut y = at.1;
        if y + bh > h - 6.0 {
            // No room below. Above the thing then.
            y = (at.1 - bh - 60.0).max(6.0);
        }
        let b = gsk::PathBuilder::new();
        b.add_rounded_rect(&gsk::RoundedRect::from_rect(rect(x, y, bw, bh), 9.0));
        let p = b.to_path();
        s.push_opacity(share);
        s.append_stroke(&p, &gsk::Stroke::new(2.0), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.25));
        s.append_fill(&p, gsk::FillRule::Winding, color);
        s.save();
        s.translate(&Point::new(x as f32 + 10.0, y as f32 + 6.0));
        s.append_layout(&l, &on(color));
        s.restore();
        s.pop();
    }

    fn number(&self, s: &gtk::Snapshot, n: usize, (x, y): (f64, f64), height: f64, color: &gdk::RGBA) {
        let l = self.layout(&n.to_string(), 12, true);
        let (lw, lh) = l.pixel_size();
        let (bw, bh) = (f64::from(lw) + 10.0, f64::from(lh) + 2.0);
        // Beside it at the left, and only its edge is covered. A thing at the edge of the screen keeps it on the screen.
        let (x, y) = ((x - bw + 5.0).max(0.0), (y + (height - bh) / 2.0).max(0.0));
        let b = gsk::PathBuilder::new();
        b.add_rounded_rect(&gsk::RoundedRect::from_rect(rect(x, y, bw, bh), 6.0));
        let p = b.to_path();
        s.append_stroke(&p, &gsk::Stroke::new(2.0), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.3));
        s.append_fill(&p, gsk::FillRule::Winding, color);
        s.save();
        s.translate(&Point::new(x as f32 + 5.0, y as f32 + 1.0));
        s.append_layout(&l, &on(color));
        s.restore();
    }

    /// The hood of the stagehand, with the slit for the eyes.
    fn companion(&self, s: &gtk::Snapshot, (x, y): (f64, f64), color: &gdk::RGBA) {
        s.save();
        s.translate(&Point::new(x as f32 + 6.0, y as f32 + 6.0));
        let hood = gsk::Path::parse("M13 0C5 0 1 6 1 13v9c0 3 2 5 5 5h14c3 0 5-2 5-5v-9c0-7-4-13-12-13z").expect("our own path is right");
        s.append_stroke(&hood, &gsk::Stroke::new(3.0), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.35));
        s.append_fill(&hood, gsk::FillRule::Winding, &gdk::RGBA::new(0.06, 0.07, 0.1, 1.0));
        s.append_stroke(&hood, &gsk::Stroke::new(1.6), color);
        let b = gsk::PathBuilder::new();
        b.move_to(7.5, 13.5);
        b.line_to(18.5, 13.5);
        s.append_stroke(&b.to_path(), &gsk::Stroke::builder(4.0).line_cap(gsk::LineCap::Round).build(), color);
        s.restore();
    }
}

thread_local! {
    static LAYER: RefCell<Option<(gtk::Window, Canvas)>> = const { RefCell::new(None) };
    /// Keeps an eye on the windows, so that drawings move along.
    static GUARD: RefCell<Option<Box<dyn std::any::Any>>> = const { RefCell::new(None) };
}

fn leave() {
    GUARD.take();
    if let Some((w, _)) = LAYER.take() {
        w.destroy();
    }
}

/// The layer on the screen that is in use. Made when there is something to draw.
fn layer() -> Option<Canvas> {
    if let Some(c) = LAYER.with_borrow(|l| l.as_ref().map(|l| l.1.clone())) {
        // It was about to leave.
        if c.imp().gone.take().is_some() {
            c.clear();
        }
        return Some(c);
    }
    let all = shell();
    let state = all.desk.state();
    let screen = state.screens.iter().find(|s| s.focused).or(state.screens.first())?;
    let w = panel::surface(&shell().app, "drawing", Layer::Overlay);
    w.set_keyboard_mode(KeyboardMode::None);
    w.set_exclusive_zone(-1);
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        w.set_anchor(e, true);
    }
    panel::stretch(&w);
    w.set_monitor(panel::monitor(&screen.name).as_ref());
    let c = Canvas::new();
    c.imp().corner.set((screen.x.into(), screen.y.into()));
    w.set_child(Some(&c));
    drop(state);
    w.present();
    // Clicks go to what lies below.
    if let Some(s) = w.surface() {
        // GTK sets it again when it learns how large the screen is.
        s.connect_layout(|s, _, _| {
            let s = s.clone();
            glib::idle_add_local_once(move || s.set_input_region(Some(&gtk::cairo::Region::create())));
        });
        s.set_input_region(Some(&gtk::cairo::Region::create()));
    }
    let weak = c.downgrade();
    GUARD.replace(Some(Box::new(shell().desk.on_state(move |_| {
        if let Some(c) = weak.upgrade() {
            c.queue_draw();
        }
    }))));
    LAYER.replace(Some((w, c.clone())));
    Some(c)
}

impl Canvas {
    fn clear(&self) {
        let me = self.imp();
        me.marks.borrow_mut().clear();
        me.numbers.take();
        me.flight.take();
        me.frame.take();
    }

    /// Nothing is left that anybody would want to see.
    fn is_empty(&self) -> bool {
        let me = self.imp();
        me.marks.borrow().is_empty() && me.numbers.borrow().is_none() && me.frame.get().is_none() && me.flight.get().is_none()
    }
}

/// Draws something, or moves what has this number.
pub fn show(d: Drawing) {
    let Some(c) = layer() else { return };
    let color = if d.color.is_empty() { rgba(&shell().live.get::<Kuroko>().color, &c) } else { rgba(&d.color, &c) };
    // Said, too: who doesn't see it wants to know what is pointed at.
    if !d.text.is_empty() {
        c.announce(&d.text, gtk::AccessibleAnnouncementPriority::Medium);
    }
    let mut marks = c.imp().marks.borrow_mut();
    match marks.iter_mut().find(|m| m.d.number == d.number) {
        Some(m) => m.d = d,
        None => marks.push(Mark { d, since: now(), color }),
    }
    drop(marks);
    c.run();
}

pub fn numbers(window: u64, areas: Vec<Area>) {
    let Some(c) = layer() else { return };
    c.imp().numbers.replace(Some((window, areas)));
    c.run();
}

/// The companion flies there.
pub fn go(window: u64, x: f64, y: f64) {
    let Some(c) = layer() else { return };
    let Some((ox, oy, ..)) = c.corner_of(window) else { return };
    let to = (ox + x, oy + y);
    let me = c.imp();
    let from = me.flight.get().map_or_else(
        || {
            // The first time it comes from the mouse, where the person looks.
            let p = shell().desk.fresh().pointer.unwrap_or_default();
            let (cx, cy) = me.corner.get();
            (f64::from(p.0) - cx, f64::from(p.1) - cy)
        },
        |f| {
            // From where it is now, also in the middle of a flight.
            let k = ease((now() - f.since) as f64 / 1000.0 / f.takes.max(1.0));
            (f.from.0 + (f.to.0 - f.from.0) * k, f.from.1 + (f.to.1 - f.from.1) * k)
        },
    );
    let far = (to.0 - from.0).hypot(to.1 - from.1);
    let speed = shell().live.get::<Kuroko>().companion_speed.clamp(0.2, 5.0);
    let takes = (FLIES * (far / 900.0).sqrt().clamp(0.3, 1.2)) / speed;
    me.flight.set(Some(Flight { from, to, since: now(), takes }));
    c.run();
}

/// Marks the window that is worked in, or nothing any more.
pub fn frame(window: Option<u64>) {
    if window.is_none() && LAYER.with_borrow(Option::is_none) {
        return;
    }
    let Some(c) = layer() else { return };
    c.imp().frame.set(window);
    c.queue_draw();
}

/// What was drawn goes. The companion and the frame stay until the task is done.
pub fn wipe() {
    let Some(c) = LAYER.with_borrow(|l| l.as_ref().map(|l| l.1.clone())) else { return };
    c.imp().marks.borrow_mut().clear();
    c.imp().numbers.take();
    if c.is_empty() { fade() } else { c.queue_draw() }
}

/// A task is over: the companion goes, and what it drew stays for the service to take away.
pub fn rest() {
    let Some(c) = LAYER.with_borrow(|l| l.as_ref().map(|l| l.1.clone())) else { return };
    c.imp().frame.take();
    let c = Rc::new(c);
    let since = c.imp().flight.get().map(|f| f.since);
    glib::timeout_add_local_once(Duration::from_millis(900), move || {
        // Unless it has something to do again.
        if c.imp().flight.get().map(|f| f.since) == since && c.imp().frame.get().is_none() {
            c.imp().flight.take();
            if c.is_empty() { fade() } else { c.queue_draw() }
        }
    });
}

fn fade() {
    let Some(c) = LAYER.with_borrow(|l| l.as_ref().map(|l| l.1.clone())) else { return };
    if still() {
        return leave();
    }
    c.imp().gone.set(Some(now()));
    c.run();
}
