// SPDX-License-Identifier: GPL-3.0-or-later
//! A line that shows the last minute.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use gtk::{gdk, prelude::*};

const POINTS: usize = 60;

#[derive(Clone)]
pub struct Graph {
    pub area: gtk::DrawingArea,
    /// Several lines can share a graph, such as received and sent.
    values: Rc<RefCell<Vec<VecDeque<f64>>>>,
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
        let values = Rc::new(RefCell::new(vec![VecDeque::from(vec![0.0; POINTS]); lines]));
        let area = gtk::DrawingArea::builder().content_height(height).hexpand(true).build();
        let v = values.clone();
        area.set_draw_func(move |a, cx, w, h| {
            let (w, h) = (f64::from(w), f64::from(h));
            let color = a.color();
            let accent = a.pango_context().font_map().and(gdk::Display::default()).map(|_| accent()).unwrap_or(color);
            let set = |c: &gdk::RGBA, alpha: f32| cx.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), alpha.into());
            set(&color, 0.10);
            cx.set_line_width(1.0);
            for i in 0..=4 {
                let y = (h - 1.0) * f64::from(i) / 4.0 + 0.5;
                cx.move_to(0.0, y);
                cx.line_to(w, y);
            }
            let _ = cx.stroke();
            let values = v.borrow();
            let scale = if percent { 100.0 } else { top(values.iter().flatten().copied().fold(0.0, f64::max)) };
            for (n, line) in values.iter().enumerate() {
                let step = w / (POINTS - 1) as f64;
                let y = |v: f64| h - (v / scale).clamp(0.0, 1.0) * (h - 2.0) - 1.0;
                for (i, v) in line.iter().enumerate() {
                    if i == 0 { cx.move_to(0.0, y(*v)) } else { cx.line_to(i as f64 * step, y(*v)) }
                }
                set(&accent, if n == 0 { 1.0 } else { 0.55 });
                // The second line is dashed, so nobody has to tell colours apart.
                cx.set_dash(if n == 0 { &[] } else { &[5.0, 4.0] }, 0.0);
                cx.set_line_width(2.0);
                let _ = cx.stroke_preserve();
                cx.line_to(w, h);
                cx.line_to(0.0, h);
                cx.close_path();
                set(&accent, 0.12);
                let _ = cx.fill();
            }
        });
        Self { area, values }
    }

    pub fn push(&self, new: &[f64]) {
        for (line, v) in self.values.borrow_mut().iter_mut().zip(new) {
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
