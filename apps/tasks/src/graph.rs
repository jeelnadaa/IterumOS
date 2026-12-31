// SPDX-License-Identifier: GPL-3.0-or-later
//! A line that shows the last minute.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use gtk::{gdk, prelude::*};

const POINTS: usize = 60;
const SHORT: usize = 40;

#[derive(Clone)]
pub struct Graph {
    pub area: gtk::DrawingArea,
    /// Several lines can share a graph, such as received and sent.
    values: Rc<RefCell<Vec<VecDeque<f64>>>>,
    empty: Rc<Cell<bool>>,
}

/// The top of the scale: a round number a bit above the highest value.
fn top(highest: f64) -> f64 {
    let mut t = 1000.0;
    while t < highest {
        t *= if format!("{t:.0}").starts_with('2') { 2.5 } else { 2.0 };
    }
    t
}

impl Graph {
    /// `percent` fixes the scale at 100. Otherwise it follows the values.
    pub fn new(lines: usize, percent: bool, height: i32) -> Self {
        Self::made(lines, percent, height, POINTS)
    }

    /// A small one without lines behind it, whose colour fades downwards.
    pub fn small(percent: bool) -> Self {
        Self::made(1, percent, 40, SHORT)
    }

    fn made(lines: usize, percent: bool, height: i32, points: usize) -> Self {
        let small = points == SHORT;
        let values = Rc::new(RefCell::new(vec![VecDeque::from(vec![0.0; points]); lines]));
        let area = gtk::DrawingArea::builder().content_height(height).hexpand(true).build();
        let v = values.clone();
        area.set_draw_func(move |a, cx, w, h| {
            let (w, h) = (f64::from(w), f64::from(h));
            let color = a.color();
            let accent = a.pango_context().font_map().and(gdk::Display::default()).map(|_| accent()).unwrap_or(color);
            let set = |c: &gdk::RGBA, alpha: f32| cx.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), alpha.into());
            set(&color, 0.10);
            cx.set_line_width(1.0);
            for i in 0..if small { 0 } else { 5 } {
                let y = (h - 1.0) * f64::from(i) / 4.0 + 0.5;
                cx.move_to(0.0, y);
                cx.line_to(w, y);
            }
            let _ = cx.stroke();
            let values = v.borrow();
            let scale = if percent { 100.0 } else { top(values.iter().flatten().copied().fold(0.0, f64::max)) };
            for (n, line) in values.iter().enumerate() {
                let step = w / (points - 1) as f64;
                let y = |v: f64| h - (v / scale).clamp(0.0, 1.0) * (h - 2.0) - 1.0;
                for (i, v) in line.iter().enumerate() {
                    if i == 0 { cx.move_to(0.0, y(*v)) } else { cx.line_to(i as f64 * step, y(*v)) }
                }
                set(&accent, if n == 0 { 1.0 } else { 0.55 });
                // The second line is dashed, so nobody has to tell colours apart.
                cx.set_dash(if n == 0 { &[] } else { &[5.0, 4.0] }, 0.0);
                cx.set_line_width(if small { 1.6 } else { 2.0 });
                cx.set_line_join(gtk::cairo::LineJoin::Round);
                let _ = cx.stroke_preserve();
                cx.line_to(w, h);
                cx.line_to(0.0, h);
                cx.close_path();
                if small {
                    let g = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
                    let (r, gr, b) = (accent.red().into(), accent.green().into(), accent.blue().into());
                    g.add_color_stop_rgba(0.0, r, gr, b, 0.4);
                    g.add_color_stop_rgba(1.0, r, gr, b, 0.0);
                    let _ = cx.set_source(&g);
                } else {
                    set(&accent, 0.12);
                }
                let _ = cx.fill();
            }
        });
        Self { area, values, empty: Rc::new(Cell::new(true)) }
    }

    pub fn push(&self, new: &[f64]) {
        // What was before the first look isn't known. A line from nothing would look like a jump.
        let first = self.empty.replace(false);
        for (line, v) in self.values.borrow_mut().iter_mut().zip(new) {
            if first {
                line.iter_mut().for_each(|o| *o = *v);
            }
            line.pop_front();
            line.push_back(*v);
        }
        if self.area.is_mapped() {
            self.area.queue_draw();
        }
    }
}

thread_local! {
    static ACCENT: RefCell<gdk::RGBA> = const { RefCell::new(gdk::RGBA::WHITE) };
}

pub fn set_accent(text: &str) {
    if let Ok(c) = gdk::RGBA::parse(text) {
        ACCENT.with(|a| a.replace(c));
    }
}

fn accent() -> gdk::RGBA {
    ACCENT.with(|a| *a.borrow())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_scale_is_round_and_never_too_small() {
        for (v, want) in [(0.0, 1000.0), (1000.0, 1000.0), (1001.0, 2000.0), (2100.0, 5000.0), (7000.0, 10_000.0), (4.2e8, 5e8)] {
            assert_eq!(super::top(v), want, "{v}");
        }
    }
}
