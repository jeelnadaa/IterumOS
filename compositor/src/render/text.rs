// SPDX-License-Identifier: GPL-3.0-or-later
//! Titles and the buttons in title bars.

use std::collections::HashMap;

use cairo::{Context, Format, ImageSurface};
use iterum_components::WindowButton;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::utils::{Physical, Point, Transform};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Line {
    text: String,
    font: String,
    size: u32,
    color: String,
    room: (i32, i32),
    scale: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ButtonLook {
    pub button: WindowButton,
    pub hover: bool,
    /// The pointer is on any of the buttons. Circles then show their symbols.
    pub group_hover: bool,
    pub pressed: bool,
    pub focused: bool,
    pub dark: bool,
    pub maximized: bool,
    pub circle: bool,
}

#[derive(Default)]
pub struct Texts {
    lines: HashMap<Line, (MemoryRenderBuffer, i32)>,
    buttons: HashMap<(ButtonLook, (i32, i32)), MemoryRenderBuffer>,
}

pub fn local_hour() -> i32 {
    // Pango brings GLib along, which knows the time zone.
    pango::glib::DateTime::now_local().map_or(12, |t| t.hour())
}

fn paint(width: i32, height: i32, f: impl FnOnce(&Context)) -> Option<MemoryRenderBuffer> {
    let mut surface = ImageSurface::create(Format::ARgb32, width.max(1), height.max(1)).ok()?;
    {
        let cx = Context::new(&surface).ok()?;
        f(&cx);
    }
    surface.flush();
    let (stride, w, h) = (surface.stride(), surface.width(), surface.height());
    let data = surface.data().ok()?;
    debug_assert_eq!(stride, w * 4);
    Some(MemoryRenderBuffer::from_slice(&data, Fourcc::Argb8888, (w, h), 1, Transform::Normal, None))
}

fn ink(cx: &Context, color: &str, alpha: f64) {
    let c = iterum_schema::parse_color(color).unwrap_or([1.0; 4]);
    cx.set_source_rgba(f64::from(c[0]), f64::from(c[1]), f64::from(c[2]), f64::from(c[3]) * alpha);
}

impl Texts {
    pub fn clear(&mut self) {
        self.lines.clear();
        self.buttons.clear();
    }

    /// One line of text, cut with "…" when it doesn't fit. Also returns its width in pixels.
    pub fn line(
        &mut self,
        text: &str,
        font: &str,
        size: u32,
        color: &str,
        room: (i32, i32),
        scale: f64,
    ) -> Option<(MemoryRenderBuffer, i32)> {
        if text.is_empty() {
            return None;
        }
        let key = Line { text: text.into(), font: font.into(), size, color: color.into(), room, scale: (scale * 100.0) as u32 };
        if self.lines.len() > 200 {
            self.lines.clear();
        }
        if let Some(l) = self.lines.get(&key) {
            return Some(l.clone());
        }
        let mut width = 0;
        let buffer = paint(room.0, room.1, |cx| {
            let layout = pangocairo::functions::create_layout(cx);
            let mut d = pango::FontDescription::from_string(font);
            d.set_absolute_size(f64::from(size) * 96.0 / 72.0 * scale * f64::from(pango::SCALE));
            layout.set_font_description(Some(&d));
            // A title could be a whole page of text.
            layout.set_text(&text.chars().take(300).map(|c| if c.is_control() { ' ' } else { c }).collect::<String>());
            layout.set_width(room.0 * pango::SCALE);
            layout.set_ellipsize(pango::EllipsizeMode::End);
            layout.set_single_paragraph_mode(true);
            let (w, h) = layout.pixel_size();
            width = w.min(room.0);
            ink(cx, color, 1.0);
            cx.move_to(0.0, f64::from((room.1 - h) / 2));
            pangocairo::functions::show_layout(cx, &layout);
        })?;
        self.lines.insert(key, (buffer.clone(), width));
        Some((buffer, width))
    }

    pub fn button(&mut self, look: ButtonLook, size: (i32, i32), scale: f64) -> MemoryRenderBuffer {
        if let Some(b) = self.buttons.get(&(look, size)) {
            return b.clone();
        }
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let buffer = paint(size.0, size.1, |cx| {
            let fg = if look.dark { "#F6FAFC" } else { "#111619" };
            let faint = if look.focused || look.hover { 1.0 } else { 0.55 };
            if look.circle {
                let color = match look.button {
                    _ if !look.focused && !look.group_hover => {
                        if look.dark {
                            "#4A5158"
                        } else {
                            "#C3CBD0"
                        }
                    }
                    WindowButton::Close => "#E5534B",
                    WindowButton::Minimize => "#E3B341",
                    WindowButton::Maximize => "#57AB5A",
                };
                let r = 6.5 * scale;
                cx.arc(w / 2.0, h / 2.0, r, 0.0, std::f64::consts::TAU);
                ink(cx, color, if look.pressed { 0.7 } else { 1.0 });
                let _ = cx.fill();
                if look.group_hover {
                    ink(cx, "#15171C", 0.8);
                    symbol(cx, look, w / 2.0, h / 2.0, 3.0 * scale, 1.4 * scale);
                }
                return;
            }
            let close = look.button == WindowButton::Close;
            if look.hover {
                let (color, alpha) = match (close, look.pressed) {
                    (true, false) => ("#C42B1C", 1.0),
                    (true, true) => ("#C42B1C", 0.75),
                    (false, false) => (fg, 0.09),
                    (false, true) => (fg, 0.16),
                };
                ink(cx, color, alpha);
                let _ = cx.paint();
            }
            ink(cx, if close && look.hover { "#FFFFFF" } else { fg }, faint);
            symbol(cx, look, w / 2.0, h / 2.0, 5.0 * scale, (1.1 * scale).max(1.0));
        });
        let buffer = buffer.unwrap_or_else(|| MemoryRenderBuffer::new(Fourcc::Argb8888, (1, 1), 1, Transform::Normal, None));
        if self.buttons.len() > 200 {
            self.buttons.clear();
        }
        self.buttons.insert((look, size), buffer.clone());
        buffer
    }
}

/// The line drawings on the buttons, `r` pixels in each direction from the middle.
fn symbol(cx: &Context, look: ButtonLook, x: f64, y: f64, r: f64, width: f64) {
    cx.set_line_width(width);
    // Lines on whole pixels stay sharp.
    let s = |v: f64| v.floor() + if (width.round() as i64) % 2 == 1 { 0.5 } else { 0.0 };
    match look.button {
        WindowButton::Close => {
            cx.move_to(x - r, y - r);
            cx.line_to(x + r, y + r);
            cx.move_to(x + r, y - r);
            cx.line_to(x - r, y + r);
        }
        WindowButton::Minimize => {
            cx.move_to(s(x - r), s(y));
            cx.line_to(s(x + r), s(y));
        }
        WindowButton::Maximize if look.maximized => {
            let k = r * 0.4;
            cx.rectangle(s(x - r), s(y - r + k), (2.0 * r - k).round(), (2.0 * r - k).round());
            cx.move_to(s(x - r + k), s(y - r + k));
            cx.line_to(s(x - r + k), s(y - r));
            cx.line_to(s(x + r), s(y - r));
            cx.line_to(s(x + r), s(y + r - k));
            cx.line_to(s(x + r - k), s(y + r - k));
        }
        WindowButton::Maximize => cx.rectangle(s(x - r), s(y - r), (2.0 * r).round(), (2.0 * r).round()),
    }
    let _ = cx.stroke();
}

pub fn element(
    renderer: &mut GlesRenderer,
    buffer: &MemoryRenderBuffer,
    at: Point<i32, Physical>,
    alpha: f32,
) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
    MemoryRenderBufferRenderElement::from_buffer(renderer, at.to_f64(), buffer, Some(alpha), None, None, Kind::Unspecified).ok()
}
