// SPDX-License-Identifier: GPL-3.0-or-later
//! The pointer's picture, from the chosen pointer theme.

use std::collections::HashMap;
use std::time::Duration;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::input::pointer::CursorIcon;
use smithay::utils::{Physical, Point, Transform};
use tracing::warn;
use xcursor::CursorTheme;
use xcursor::parser::parse_xcursor;

struct Frame {
    buffer: MemoryRenderBuffer,
    hot: Point<i32, Physical>,
    delay: Duration,
}

#[derive(Default)]
pub struct Cursors {
    all: HashMap<(CursorIcon, u32), Vec<Frame>>,
    /// The pointer on screen is animated, such as the waiting circle.
    pub moving: bool,
}

/// Drawn by ourselves, so there is a pointer even without any theme installed.
fn plain(size: u32) -> Frame {
    let n = size.max(12) as i32;
    let mut data = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (f64::from(x) / f64::from(n), f64::from(y) / f64::from(n));
            let inside = |m: f64| fx >= m && fy >= fx * 1.0 + m && fy <= 0.95 - fx * 0.45 - m && fx < 0.65;
            let v = if inside(0.06) {
                Some(255)
            } else if inside(0.0) {
                Some(20)
            } else {
                None
            };
            if let Some(v) = v {
                data[((y * n + x) * 4) as usize..][..4].copy_from_slice(&[v, v, v, 255]);
            }
        }
    }
    Frame {
        buffer: MemoryRenderBuffer::from_slice(&data, Fourcc::Argb8888, (n, n), 1, Transform::Normal, None),
        hot: (0, 0).into(),
        delay: Duration::ZERO,
    }
}

fn load(icon: CursorIcon, theme: &str, size: u32) -> Vec<Frame> {
    let theme = CursorTheme::load(theme);
    let names = [icon.name()].into_iter().chain(icon.alt_names().iter().copied()).chain(["default", "left_ptr"]);
    let images = names.filter_map(|n| theme.load_icon(n)).find_map(|p| parse_xcursor(&std::fs::read(p).ok()?));
    let Some(images) = images.filter(|i| !i.is_empty()) else {
        warn!("The pointer theme has no picture for \"{}\"", icon.name());
        return vec![plain(size)];
    };
    let best = images.iter().map(|i| i.size).min_by_key(|s| (i64::from(*s) - i64::from(size)).abs()).unwrap_or(size);
    images
        .into_iter()
        .filter(|i| i.size == best)
        .map(|i| Frame {
            buffer: MemoryRenderBuffer::from_slice(
                &i.pixels_rgba,
                Fourcc::Argb8888,
                (i.width as i32, i.height as i32),
                1,
                Transform::Normal,
                None,
            ),
            hot: (i.xhot as i32, i.yhot as i32).into(),
            delay: Duration::from_millis(u64::from(i.delay)),
        })
        .collect()
}

impl Cursors {
    pub fn clear(&mut self) {
        self.all.clear();
    }

    pub fn element(
        &mut self,
        renderer: &mut GlesRenderer,
        icon: CursorIcon,
        theme: &str,
        size: f64,
        at: Point<f64, Physical>,
        now: Duration,
    ) -> Option<(MemoryRenderBufferRenderElement<GlesRenderer>, bool)> {
        let size = size.round().max(1.0) as u32;
        let frames = self.all.entry((icon, size)).or_insert_with(|| load(icon, theme, size));
        let total: Duration = frames.iter().map(|f| f.delay).sum();
        let mut frame = frames.first()?;
        if !total.is_zero() {
            let mut t = Duration::from_nanos((now.as_nanos() % total.as_nanos()) as u64);
            for f in frames.iter() {
                frame = f;
                if t < f.delay {
                    break;
                }
                t -= f.delay;
            }
        }
        let place = at.to_i32_round::<i32>() - frame.hot;
        let e =
            MemoryRenderBufferRenderElement::from_buffer(renderer, place.to_f64(), &frame.buffer, None, None, None, Kind::Cursor).ok()?;
        Some((e, frames.len() > 1))
    }
}
