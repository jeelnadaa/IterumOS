// SPDX-License-Identifier: GPL-3.0-or-later
//! Movement over time: curves and springs.

use std::time::Duration;

use iterum_components::{Animation, AnimationStyle, Animations, Moment};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    Bezier { x1: f64, y1: f64, x2: f64, y2: f64 },
    Spring { stiffness: f64, damping: f64, mass: f64 },
}

impl Curve {
    const SMOOTH: Self = Self::Bezier { x1: 0.2, y1: 0.0, x2: 0.0, y2: 1.0 };

    pub fn find(name: &str, all: &Animations) -> Self {
        if let Some(c) = all.curves.iter().find(|c| c.name == name) {
            return Self::Bezier { x1: c.x1, y1: c.y1, x2: c.x2, y2: c.y2 };
        }
        if let Some(s) = all.springs.iter().find(|s| s.name == name) {
            return Self::Spring { stiffness: s.stiffness, damping: s.damping, mass: s.mass };
        }
        match name {
            "linear" => Self::Linear,
            "ease" => Self::Bezier { x1: 0.25, y1: 0.1, x2: 0.25, y2: 1.0 },
            "snappy" => Self::Bezier { x1: 0.05, y1: 0.9, x2: 0.1, y2: 1.05 },
            "bounce" => Self::Bezier { x1: 0.34, y1: 1.56, x2: 0.64, y2: 1.0 },
            "spring" => Self::Spring { stiffness: 300.0, damping: 0.8, mass: 1.0 },
            _ => Self::SMOOTH,
        }
    }

    /// How far along at a share of the time. 0 is the start and 1 the end; springs and some curves go past it.
    pub fn at(self, t: f64, duration: Duration) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Self::Linear => t,
            Self::Bezier { x1, y1, x2, y2 } => {
                let point = |a: f64, b: f64, s: f64| 3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3);
                // x grows with s, so halving always finds the place.
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..24 {
                    let middle = (low + high) / 2.0;
                    if point(x1, x2, middle) < t { low = middle } else { high = middle }
                }
                point(y1, y2, (low + high) / 2.0)
            }
            Self::Spring { stiffness, damping, mass } => {
                let time = t * duration.as_secs_f64().max(0.001) * 2.5;
                let w = (stiffness / mass).sqrt();
                let left = if damping < 1.0 {
                    let wd = w * (1.0 - damping * damping).sqrt();
                    (-damping * w * time).exp() * ((wd * time).cos() + damping * w / wd * (wd * time).sin())
                } else {
                    (1.0 + w * time) * (-w * time).exp()
                };
                // Ends exactly at the target, whatever the spring was still doing.
                let settle = 1.0 - (t - 0.8).max(0.0) / 0.2;
                1.0 - left * settle
            }
        }
    }
}

/// How one kind of movement plays, with the user's settings applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub style: AnimationStyle,
    pub duration: Duration,
    pub curve: Curve,
    pub from: f64,
}

/// `None` when it shouldn't move at all.
pub fn play(moment: Moment, all: &Animations, reduce_motion: bool) -> Option<Play> {
    if !all.enabled || reduce_motion {
        return None;
    }
    let usual = Animation {
        moment,
        duration: match moment {
            Moment::WindowClose | Moment::Panel | Moment::Border | Moment::Fade => 150,
            Moment::Desktop | Moment::HiddenDesktop => 280,
            Moment::Overview => 420,
            Moment::Press => 600,
            _ => 200,
        },
        ..Animation::default()
    };
    let a = all.animations.iter().find(|a| a.moment == moment).unwrap_or(&usual);
    let duration = Duration::from_secs_f64(f64::from(a.duration) / 1000.0 / all.speed.max(0.01));
    if a.style == AnimationStyle::None || duration.is_zero() {
        return None;
    }
    Some(Play { style: a.style, duration, curve: Curve::find(&a.curve, all), from: a.from })
}

/// Two desktops that are seen at once: one comes, and pushes the other one out.
#[derive(Clone, Copy, Debug)]
pub struct Slide {
    /// The one that goes.
    pub other: u32,
    /// Which way it goes: 1 is to the left or up.
    pub way: i32,
    pub style: AnimationStyle,
    /// How much of the new one could be seen when this began.
    pub from: f64,
    /// Nothing while fingers on the touchpad hold it.
    pub tween: Option<Tween>,
}

impl Slide {
    pub fn progress(&self, now: Duration) -> f64 {
        self.from + (1.0 - self.from) * self.tween.map_or(0.0, |t| t.progress(now))
    }

    pub fn done(&self, now: Duration) -> bool {
        self.tween.is_some_and(|t| t.done(now))
    }
}

/// How far a desktop is pulled when the fingers went `along` of `full`. Without another one on that side it gives way a
/// little, and then no more, so that one feels where the end is.
pub fn pulled(along: f64, full: f64, has_other: bool) -> f64 {
    let p = (along.abs() / full.max(1.0)).min(1.0);
    if has_other { p } else { 0.12 * (1.0 - (-2.5 * p).exp()) }
}

/// Something that moves from one value to another.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    start: Duration,
    play: Play,
}

impl Tween {
    pub fn new(now: Duration, play: Play) -> Self {
        Self { start: now, play }
    }

    pub fn play(&self) -> Play {
        self.play
    }

    pub fn done(&self, now: Duration) -> bool {
        now.saturating_sub(self.start) >= self.play.duration
    }

    pub fn progress(&self, now: Duration) -> f64 {
        let t = now.saturating_sub(self.start).as_secs_f64() / self.play.duration.as_secs_f64();
        self.play.curve.at(t, self.play.duration)
    }

    /// From 0 to 1, never past the ends. For opacity.
    pub fn share(&self, now: Duration) -> f64 {
        self.progress(now).clamp(0.0, 1.0)
    }
}

pub fn mix(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: Duration = Duration::from_millis(300);

    #[test]
    fn a_desktop_follows_the_fingers_and_goes_on_from_there() {
        assert_eq!((pulled(0.0, 300.0, true), pulled(-150.0, 300.0, true), pulled(900.0, 300.0, true)), (0.0, 0.5, 1.0));
        let end: Vec<f64> = [0.0, 100.0, 300.0, 3000.0].map(|a| pulled(a, 300.0, false)).to_vec();
        assert!(end[0] == 0.0 && end[1] < end[2] && end[2] == end[3] && end[3] < 0.12, "{end:?}");
        let play = play(Moment::Desktop, &Animations::default(), false).unwrap();
        let s = Slide { other: 2, way: 1, style: play.style, from: 0.4, tween: None };
        assert_eq!((s.progress(Duration::from_secs(9)), s.done(Duration::from_secs(9))), (0.4, false), "held, it waits");
        let s = Slide { tween: Some(Tween::new(Duration::ZERO, play)), ..s };
        assert!((s.progress(Duration::ZERO) - 0.4).abs() < 1e-9 && (s.progress(Duration::from_secs(9)) - 1.0).abs() < 1e-9);
        assert!(s.done(Duration::from_secs(9)));
    }

    #[test]
    fn every_curve_starts_and_ends_exactly() {
        let all = Animations::default();
        for name in ["smooth", "linear", "ease", "snappy", "bounce", "spring", "unknown"] {
            let c = Curve::find(name, &all);
            assert_eq!(c.at(0.0, D), 0.0, "{name}");
            assert_eq!(c.at(1.0, D), 1.0, "{name}");
            assert!((c.at(0.999, D) - 1.0).abs() < 0.02, "{name} jumps at the end: {}", c.at(0.999, D));
            for i in 0..=100 {
                let v = c.at(f64::from(i) / 100.0, D);
                assert!(v.is_finite() && (-0.5..=1.6).contains(&v), "{name} {i}: {v}");
            }
        }
    }

    #[test]
    fn a_straight_bezier_is_a_line() {
        let c = Curve::Bezier { x1: 0.25, y1: 0.25, x2: 0.75, y2: 0.75 };
        for i in 0..=10 {
            let t = f64::from(i) / 10.0;
            assert!((c.at(t, D) - t).abs() < 0.001);
        }
    }

    #[test]
    fn settings_apply() {
        let mut all = Animations { speed: 2.0, ..Default::default() };
        assert_eq!(play(Moment::WindowOpen, &all, false).unwrap().duration, Duration::from_millis(100));
        assert_eq!(play(Moment::WindowOpen, &all, true), None);
        all.animations = vec![Animation { moment: Moment::WindowOpen, style: AnimationStyle::None, ..Default::default() }];
        assert_eq!(play(Moment::WindowOpen, &all, false), None);
        all.enabled = false;
        assert_eq!(play(Moment::Desktop, &all, false), None);
    }
}
