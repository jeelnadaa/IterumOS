// SPDX-License-Identifier: GPL-3.0-or-later
//! Where windows snap to.

use smithay::utils::{Logical, Point, Rectangle};

pub type Rect = Rectangle<i32, Logical>;

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rectangle::new((x, y).into(), (w, h).into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "left" => Self::Left,
            "right" => Self::Right,
            "up" => Self::Up,
            "down" => Self::Down,
            _ => return None,
        })
    }
}

/// A part of the screen a window can fill, as shares of its width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

const fn zone(x: f64, y: f64, w: f64, h: f64) -> Zone {
    Zone { x, y, w, h }
}

impl Zone {
    pub const LEFT: Self = zone(0.0, 0.0, 0.5, 1.0);
    pub const RIGHT: Self = zone(0.5, 0.0, 0.5, 1.0);
    pub const TOP: Self = zone(0.0, 0.0, 1.0, 0.5);
    pub const BOTTOM: Self = zone(0.0, 0.5, 1.0, 0.5);
    pub const TOP_LEFT: Self = zone(0.0, 0.0, 0.5, 0.5);
    pub const TOP_RIGHT: Self = zone(0.5, 0.0, 0.5, 0.5);
    pub const BOTTOM_LEFT: Self = zone(0.0, 0.5, 0.5, 0.5);
    pub const BOTTOM_RIGHT: Self = zone(0.5, 0.5, 0.5, 0.5);

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "left" => Self::LEFT,
            "right" => Self::RIGHT,
            "top" | "up" => Self::TOP,
            "bottom" | "down" => Self::BOTTOM,
            "left-half" => Self::LEFT,
            "right-half" => Self::RIGHT,
            "top-left" => Self::TOP_LEFT,
            "top-right" => Self::TOP_RIGHT,
            "bottom-left" => Self::BOTTOM_LEFT,
            "bottom-right" => Self::BOTTOM_RIGHT,
            // "x y w h" as shares, from the snap layouts panel.
            _ => {
                let mut n = text.split_whitespace().map(str::parse::<f64>);
                let z = zone(n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?);
                let fits = z.x >= 0.0 && z.y >= 0.0 && z.w > 0.0 && z.h > 0.0 && z.x + z.w <= 1.0001 && z.y + z.h <= 1.0001;
                if n.next().is_some() || !fits {
                    return None;
                }
                z
            }
        })
    }

    /// The place on the screen. Edges are rounded, not sizes, so neighbours
    /// touch without a gap or overlap.
    pub fn place(self, area: Rect, gap: i32) -> Rect {
        let at = |start: i32, size: i32, share: f64| start + (f64::from(size) * share).round() as i32;
        let (x1, x2) = (at(area.loc.x, area.size.w, self.x), at(area.loc.x, area.size.w, self.x + self.w));
        let (y1, y2) = (at(area.loc.y, area.size.h, self.y), at(area.loc.y, area.size.h, self.y + self.h));
        inset(rect(x1, y1, x2 - x1, y2 - y1), gap)
    }
}

pub fn inset(r: Rect, by: i32) -> Rect {
    rect(r.loc.x + by, r.loc.y + by, (r.size.w - 2 * by).max(1), (r.size.h - 2 * by).max(1))
}

/// What the arrow keys with Super do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snap {
    To(Zone),
    Maximize,
    Restore,
    Minimize,
    /// Continue on the next screen in this direction.
    NextScreen(Dir),
}

/// Where a window is now, for deciding what an arrow key does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    Free,
    Maximized,
    In(Zone),
}

/// The same steps as in Windows: halves, then quarters, then back.
pub fn arrow(now: Now, dir: Dir) -> Snap {
    use Dir::*;
    match (now, dir) {
        (Now::Free, Left) | (Now::Maximized, Left) => Snap::To(Zone::LEFT),
        (Now::Free, Right) | (Now::Maximized, Right) => Snap::To(Zone::RIGHT),
        (Now::Free, Up) => Snap::Maximize,
        (Now::Free, Down) => Snap::Minimize,
        (Now::Maximized, Up) => Snap::To(Zone::TOP),
        (Now::Maximized, Down) => Snap::Restore,
        (Now::In(z), d) => match (z, d) {
            (Zone::LEFT, Up) => Snap::To(Zone::TOP_LEFT),
            (Zone::LEFT, Down) => Snap::To(Zone::BOTTOM_LEFT),
            (Zone::LEFT, Right) | (Zone::RIGHT, Left) => Snap::Restore,
            (Zone::LEFT, Left) | (Zone::RIGHT, Right) => Snap::NextScreen(d),
            (Zone::RIGHT, Up) => Snap::To(Zone::TOP_RIGHT),
            (Zone::RIGHT, Down) => Snap::To(Zone::BOTTOM_RIGHT),
            (Zone::TOP_LEFT, Right) => Snap::To(Zone::TOP_RIGHT),
            (Zone::TOP_RIGHT, Left) => Snap::To(Zone::TOP_LEFT),
            (Zone::BOTTOM_LEFT, Right) => Snap::To(Zone::BOTTOM_RIGHT),
            (Zone::BOTTOM_RIGHT, Left) => Snap::To(Zone::BOTTOM_LEFT),
            (Zone::TOP_LEFT, Down) => Snap::To(Zone::LEFT),
            (Zone::TOP_RIGHT, Down) => Snap::To(Zone::RIGHT),
            (Zone::BOTTOM_LEFT, Up) => Snap::To(Zone::LEFT),
            (Zone::BOTTOM_RIGHT, Up) => Snap::To(Zone::RIGHT),
            (Zone::TOP_LEFT | Zone::TOP_RIGHT | Zone::TOP, Up) => Snap::Maximize,
            (Zone::BOTTOM_LEFT | Zone::BOTTOM_RIGHT | Zone::BOTTOM, Down) => Snap::Minimize,
            (Zone::TOP_LEFT | Zone::BOTTOM_LEFT, Left) | (Zone::TOP_RIGHT | Zone::BOTTOM_RIGHT, Right) => Snap::NextScreen(d),
            (_, Left) => Snap::To(Zone::LEFT),
            (_, Right) => Snap::To(Zone::RIGHT),
            (_, Up) => Snap::Maximize,
            (_, Down) => Snap::Restore,
        },
    }
}

/// Where a dragged window would snap with the pointer here.
pub fn edge(pointer: Point<i32, Logical>, screen: Rect, distance: i32, top_maximizes: bool) -> Option<Snap> {
    let (x, y) = (pointer.x - screen.loc.x, pointer.y - screen.loc.y);
    let (w, h) = (screen.size.w, screen.size.h);
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let (left, right) = (x < distance, x >= w - distance);
    // Corners reach further along the edge than edges do inwards, so they are easy to hit.
    let corner = h / 8;
    Some(match (left, right) {
        (true, _) if y < corner => Snap::To(Zone::TOP_LEFT),
        (true, _) if y >= h - corner => Snap::To(Zone::BOTTOM_LEFT),
        (true, _) => Snap::To(Zone::LEFT),
        (_, true) if y < corner => Snap::To(Zone::TOP_RIGHT),
        (_, true) if y >= h - corner => Snap::To(Zone::BOTTOM_RIGHT),
        (_, true) => Snap::To(Zone::RIGHT),
        _ if y < distance && top_maximizes => Snap::Maximize,
        _ => return None,
    })
}

/// Of several places, the nearest one in a direction. Returns its position in the list.
pub fn nearest(from: Rect, dir: Dir, others: &[Rect]) -> Option<usize> {
    let middle = |r: &Rect| (r.loc.x + r.size.w / 2, r.loc.y + r.size.h / 2);
    let (x, y) = middle(&from);
    let overlap = |a: (i32, i32), b: (i32, i32)| a.0.max(b.0) < a.1.min(b.1);
    let span_x = |r: &Rect| (r.loc.x, r.loc.x + r.size.w);
    let span_y = |r: &Rect| (r.loc.y, r.loc.y + r.size.h);
    others
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (ox, oy) = middle(r);
            let (along, across, beside) = match dir {
                Dir::Left => (x - ox, (y - oy).abs(), overlap(span_y(&from), span_y(r))),
                Dir::Right => (ox - x, (y - oy).abs(), overlap(span_y(&from), span_y(r))),
                Dir::Up => (y - oy, (x - ox).abs(), overlap(span_x(&from), span_x(r))),
                Dir::Down => (oy - y, (x - ox).abs(), overlap(span_x(&from), span_x(r))),
            };
            // Windows straight ahead win over ones that are only a little closer.
            // With two equally near, the upper or left one.
            (along > 0).then_some((!beside, along + across * 2, r.loc.y, r.loc.x, i))
        })
        .min()
        .map(|(.., i)| i)
}

/// Moves a window so its title bar can still be reached.
pub fn keep_reachable(r: Rect, area: Rect) -> Rect {
    let visible = 64.min(r.size.w).min(area.size.w);
    let x = r.loc.x.clamp(area.loc.x - r.size.w + visible, area.loc.x + area.size.w - visible);
    let y = r.loc.y.clamp(area.loc.y, (area.loc.y + area.size.h - 32).max(area.loc.y));
    rect(x, y, r.size.w, r.size.h)
}

/// A place for a new window: in the middle, a little lower and to the right for each one already there.
pub fn cascade(size: (i32, i32), area: Rect, taken: &[Point<i32, Logical>]) -> Rect {
    let (w, h) = (size.0.clamp(1, area.size.w), size.1.clamp(1, area.size.h));
    let (free_w, free_h) = (area.size.w - w, area.size.h - h);
    // Each axis starts again on its own at the edge, so places repeat late.
    let at = |i: i32| {
        let step = |free: i32| if free == 0 { 0 } else { (free / 2 + i * 32) % free };
        Point::from((area.loc.x + step(free_w), area.loc.y + step(free_h)))
    };
    let clear = |p: &Point<i32, Logical>| !taken.iter().any(|t| (t.x - p.x).abs() < 12 && (t.y - p.y).abs() < 12);
    let place = (0..40).map(at).find(clear).unwrap_or_else(|| at(0));
    Rectangle::new(place, (w, h).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        rect(0, 0, 1920, 1032)
    }

    #[test]
    fn halves_and_quarters_cover_the_screen_exactly() {
        for area in [screen(), rect(100, 50, 1367, 767)] {
            let total = |zones: &[Zone]| zones.iter().map(|z| z.place(area, 0)).map(|r| r.size.w * r.size.h).sum::<i32>();
            let all = area.size.w * area.size.h;
            assert_eq!(total(&[Zone::LEFT, Zone::RIGHT]), all);
            assert_eq!(total(&[Zone::TOP_LEFT, Zone::TOP_RIGHT, Zone::BOTTOM_LEFT, Zone::BOTTOM_RIGHT]), all);
            let third = 1.0 / 3.0;
            assert_eq!(total(&[0.0, third, 2.0 * third].map(|x| zone(x, 0.0, third, 1.0))), all);
        }
    }

    #[test]
    fn arrows_do_what_windows_users_expect() {
        let steps = |start: Now, keys: &[Dir]| {
            keys.iter().fold(start, |now, d| match arrow(now, *d) {
                Snap::To(z) => Now::In(z),
                Snap::Maximize => Now::Maximized,
                Snap::Restore => Now::Free,
                other => panic!("{other:?}"),
            })
        };
        use Dir::*;
        assert_eq!(steps(Now::Free, &[Left]), Now::In(Zone::LEFT));
        assert_eq!(steps(Now::Free, &[Left, Up]), Now::In(Zone::TOP_LEFT));
        assert_eq!(steps(Now::Free, &[Left, Up, Down]), Now::In(Zone::LEFT));
        assert_eq!(steps(Now::Free, &[Left, Right]), Now::Free);
        assert_eq!(steps(Now::Free, &[Up]), Now::Maximized);
        assert_eq!(steps(Now::Free, &[Up, Down]), Now::Free);
        assert_eq!(steps(Now::Free, &[Right, Down, Left]), Now::In(Zone::BOTTOM_LEFT));
        assert_eq!(arrow(Now::Free, Down), Snap::Minimize);
        assert_eq!(arrow(Now::In(Zone::LEFT), Left), Snap::NextScreen(Left));
    }

    #[test]
    fn dragging_to_edges() {
        let at = |x, y| edge((x, y).into(), screen(), 12, true);
        assert_eq!(at(0, 500), Some(Snap::To(Zone::LEFT)));
        assert_eq!(at(1919, 500), Some(Snap::To(Zone::RIGHT)));
        assert_eq!(at(3, 20), Some(Snap::To(Zone::TOP_LEFT)));
        assert_eq!(at(1919, 1031), Some(Snap::To(Zone::BOTTOM_RIGHT)));
        assert_eq!(at(900, 0), Some(Snap::Maximize));
        assert_eq!(at(900, 500), None);
        assert_eq!(at(-1, 500), None);
        assert_eq!(edge((900, 0).into(), screen(), 12, false), None);
    }

    #[test]
    fn focus_moves_to_the_window_beside() {
        let left = rect(0, 0, 960, 1000);
        let right_top = rect(960, 0, 960, 500);
        let right_bottom = rect(960, 500, 960, 500);
        assert_eq!(nearest(left, Dir::Right, &[right_bottom, right_top]), Some(1));
        assert_eq!(nearest(right_top, Dir::Down, &[left, right_bottom]), Some(1));
        assert_eq!(nearest(right_bottom, Dir::Left, &[left, right_top]), Some(0));
        assert_eq!(nearest(left, Dir::Left, &[right_top]), None);
    }

    #[test]
    fn windows_stay_reachable() {
        let area = rect(0, 48, 1920, 1032);
        for r in [rect(-5000, -5000, 300, 200), rect(9000, 9000, 300, 200), rect(100, 100, 4000, 3000)] {
            let k = keep_reachable(r, area);
            assert!(k.loc.y >= area.loc.y && k.loc.y <= area.loc.y + area.size.h - 32, "{k:?}");
            assert!(k.loc.x + k.size.w >= area.loc.x + 64.min(k.size.w) && k.loc.x <= area.loc.x + area.size.w - 64, "{k:?}");
        }
    }

    #[test]
    fn new_windows_do_not_cover_each_other_exactly() {
        let mut taken = Vec::new();
        for _ in 0..12 {
            let r = cascade((800, 600), screen(), &taken);
            assert!(screen().contains_rect(r), "{r:?}");
            assert!(!taken.contains(&r.loc), "{r:?}");
            taken.push(r.loc);
        }
        assert_eq!(cascade((9000, 9000), screen(), &[]), screen());
    }

    #[test]
    fn zones_can_be_written_as_numbers() {
        assert_eq!(Zone::parse("0 0 0.5 1"), Some(Zone::LEFT));
        for bad in ["", "0 0 2 1", "0.8 0 0.5 1", "0 0 0 1", "a b c d", "0 0 1 1 1", "-1 0 1 1"] {
            assert_eq!(Zone::parse(bad), None, "{bad}");
        }
    }
}
