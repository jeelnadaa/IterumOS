// SPDX-License-Identifier: GPL-3.0-or-later
//! Where screens stand beside each other. Settings and `iterumctl screens` both use this.

use iterum_schema::{Record, Value};

/// Left, top, width, height.
pub type Place = (i32, i32, i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl Side {
    pub fn parse(t: &str) -> Option<Self> {
        Some(match t {
            "left-of" => Self::Left,
            "right-of" => Self::Right,
            "above" => Self::Above,
            "below" => Self::Below,
            _ => return None,
        })
    }
}

fn overlap(a: Place, b: Place) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// The place beside another screen. The edges that nearly meet are lined up, and it always touches by a
/// good piece, so that the pointer can get across.
fn beside(moved: Place, other: Place, side: Side) -> Place {
    let (_, _, w, h) = moved;
    let along = |at: i32, size: i32, start: i32, length: i32| {
        let near = length.min(size) / 8;
        for edge in [start, start + length - size, start + (length - size) / 2] {
            if (at - edge).abs() <= near {
                return edge;
            }
        }
        let touch = length.min(size) / 4;
        at.clamp(start - size + touch, start + length - touch)
    };
    let (x, y) = match side {
        Side::Left => (other.0 - w, along(moved.1, h, other.1, other.3)),
        Side::Right => (other.0 + other.2, along(moved.1, h, other.1, other.3)),
        Side::Above => (along(moved.0, w, other.0, other.2), other.1 - h),
        Side::Below => (along(moved.0, w, other.0, other.2), other.1 + other.3),
    };
    (x, y, w, h)
}

/// The nearest place where a screen that was let go fits: beside another one, and over none.
pub fn settle(moved: Place, others: &[Place]) -> Place {
    let far = |p: &Place| {
        let (dx, dy) = (i64::from(p.0 - moved.0), i64::from(p.1 - moved.1));
        dx * dx + dy * dy
    };
    let places = others.iter().flat_map(|o| [Side::Left, Side::Right, Side::Above, Side::Below].map(|s| beside(moved, *o, s)));
    places.filter(|p| !others.iter().any(|o| overlap(*p, *o))).min_by_key(far).unwrap_or(moved)
}

/// The place on one side of another screen, lined up with it.
pub fn put_beside(moved: Place, other: Place, side: Side, others: &[Place]) -> Place {
    let lined_up = match side {
        Side::Left | Side::Right => (moved.0, other.1, moved.2, moved.3),
        Side::Above | Side::Below => (other.0, moved.1, moved.2, moved.3),
    };
    let p = beside(lined_up, other, side);
    if others.iter().any(|o| overlap(p, *o)) { settle(p, others) } else { p }
}

/// Changes one value of one screen in the list of the settings.
pub fn change(all: &mut Vec<Record>, screen: &str, key: &str, value: Value) {
    let named = |r: &Record| r.get("name") == Some(&Value::Text(screen.into()));
    let i = all.iter().position(named).unwrap_or_else(|| {
        all.push([("name".to_string(), Value::Text(screen.into()))].into());
        all.len() - 1
    });
    all[i].insert(key.into(), value);
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Place = (0, 0, 1920, 1080);

    #[test]
    fn a_screen_lands_beside_another() {
        assert_eq!(settle((1700, 30, 1280, 720), &[A]), (1920, 0, 1280, 720), "to the right, tops lined up");
        assert_eq!(settle((-1200, 340, 1280, 720), &[A]), (-1280, 360, 1280, 720), "to the left, bottoms lined up");
        assert_eq!(settle((300, -500, 1280, 720), &[A]), (320, -720, 1280, 720), "above, in the middle");
        assert_eq!(settle((5000, 4000, 1280, 720), &[A]).0, 1920, "from far away it comes back");
        assert_eq!(settle((7, 9, 100, 100), &[]), (7, 9, 100, 100), "alone it can be anywhere");
    }

    #[test]
    fn it_never_covers_one_and_always_touches_one() {
        let all = [A, (1920, 0, 1280, 720), (0, 1080, 1024, 768)];
        for x in (-3000..5000).step_by(170) {
            for y in (-2000..3000).step_by(130) {
                let p = settle((x, y, 1600, 900), &all);
                assert!(!all.iter().any(|o| overlap(p, *o)), "{x},{y} covers one: {p:?}");
                // One pixel larger all around it reaches another.
                assert!(all.iter().any(|o| overlap((p.0 - 1, p.1 - 1, p.2 + 2, p.3 + 2), *o)), "{x},{y} stands alone: {p:?}");
            }
        }
    }

    #[test]
    fn sides_by_name() {
        let b = (1920, 0, 1280, 720);
        assert_eq!(put_beside(b, A, Side::Left, &[A]), (-1280, 0, 1280, 720));
        assert_eq!(put_beside(b, A, Side::Below, &[A]), (0, 1080, 1280, 720));
        let taken = put_beside(b, A, Side::Below, &[A, (0, 1080, 1000, 900)]);
        assert!(!overlap(taken, (0, 1080, 1000, 900)) && !overlap(taken, A), "{taken:?}");
        assert_eq!(Side::parse("above"), Some(Side::Above));
        assert_eq!(Side::parse("under"), None);
    }

    #[test]
    fn changing_one_keeps_the_others() {
        let mut all = vec![];
        change(&mut all, "DP-1", "scale", Value::Float(1.5));
        change(&mut all, "eDP-1", "enabled", Value::Bool(false));
        change(&mut all, "DP-1", "position", Value::Text("0,0".into()));
        assert_eq!(all.len(), 2);
        assert_eq!((all[0]["scale"].clone(), all[0]["position"].clone()), (Value::Float(1.5), Value::Text("0,0".into())));
    }
}
