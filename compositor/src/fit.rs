// SPDX-License-Identifier: GPL-3.0-or-later
//! Fits the decoration to what the PC can do (SPEC section 9). While something moves, the pictures should come as
//! often as the screen shows them. When many come late, one kind of decoration goes: first the live glass, then
//! the shadows, then the movements. No function ever goes, and `theme.effects` can fix it at any level.

use std::time::{Duration, Instant};

/// How many pictures of a movement are looked at before anything is decided. Less than a second.
const LOOK_AT: u32 = 45;
/// The first try to go back up. Something else may have kept the PC busy just then.
const TRY_AGAIN: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Everything,
    /// Glass shows the wallpaper only.
    NoLiveGlass,
    NoShadows,
    /// Things are where they belong at once.
    NoMovement,
}

impl Level {
    const ALL: [Self; 4] = [Self::Everything, Self::NoLiveGlass, Self::NoShadows, Self::NoMovement];

    fn step(self, by: i32) -> Self {
        Self::ALL[(self as i32 + by).clamp(0, 3) as usize]
    }

    pub fn as_str(self) -> &'static str {
        ["everything", "no live glass", "no shadows", "no movement"][self as usize]
    }
}

#[derive(Debug)]
pub struct Fit {
    level: Level,
    /// Where it can go up to. Without a graphics chip, live glass is never worth it.
    best: Level,
    last: Option<Instant>,
    seen: u32,
    late: u32,
    changed: Instant,
    try_again: Duration,
}

impl Fit {
    pub fn new(now: Instant) -> Self {
        Self { level: Level::default(), best: Level::default(), last: None, seen: 0, late: 0, changed: now, try_again: TRY_AGAIN }
    }

    pub fn level(&self) -> Level {
        self.level
    }

    pub fn no_graphics_chip(&mut self) {
        self.best = Level::NoLiveGlass;
        self.level = self.level.max(self.best);
    }

    /// A picture went to the screen. `moving` is whether the next one follows at once. Says whether the level
    /// changed.
    pub fn picture(&mut self, now: Instant, refresh: Duration, moving: bool) -> bool {
        let since = self.last.take().map(|l| now.duration_since(l));
        if moving {
            self.last = Some(now);
        }
        // A longer break was no late picture, but the end of one movement and the start of the next.
        if let Some(gap) = since.filter(|g| *g < Duration::from_millis(400)) {
            self.seen += 1;
            self.late += u32::from(gap > refresh.mul_f64(1.7));
        }
        let rested = now.duration_since(self.changed);
        if self.level > self.best && rested > self.try_again {
            // If it doesn't go well again, the next try comes later.
            self.try_again *= 3;
            return self.go(-1, now);
        }
        if self.seen < LOOK_AT {
            return false;
        }
        let many = self.late * 5 > self.seen * 2;
        (self.seen, self.late) = (0, 0);
        // The first pictures after a change are slow, because things are made anew.
        many && self.level < Level::NoMovement && rested > Duration::from_secs(1) && self.go(1, now)
    }

    fn go(&mut self, by: i32, now: Instant) -> bool {
        self.level = self.level.step(by);
        (self.seen, self.late, self.changed) = (0, 0, now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Duration = Duration::from_micros(16_667);

    /// Moves for a while with pictures at this distance, and says where it ends.
    fn moves(f: &mut Fit, at: &mut Instant, pictures: u32, gap: u64) -> Level {
        for _ in 0..pictures {
            *at += Duration::from_millis(gap);
            f.picture(*at, SCREEN, true);
        }
        *at += SCREEN;
        f.picture(*at, SCREEN, false);
        *at += Duration::from_secs(2);
        f.level()
    }

    #[test]
    fn a_fast_pc_keeps_everything() {
        let mut at = Instant::now();
        let mut f = Fit::new(at);
        for _ in 0..50 {
            assert_eq!(moves(&mut f, &mut at, 60, 17), Level::Everything);
        }
    }

    #[test]
    fn a_slow_one_loses_one_thing_after_the_other() {
        let mut at = Instant::now();
        let mut f = Fit::new(at);
        at += Duration::from_secs(2);
        assert_eq!(moves(&mut f, &mut at, 50, 40), Level::NoLiveGlass);
        assert_eq!(moves(&mut f, &mut at, 50, 17), Level::NoLiveGlass, "that was enough");
        assert_eq!(moves(&mut f, &mut at, 50, 40), Level::NoShadows);
        assert_eq!(moves(&mut f, &mut at, 200, 40), Level::NoMovement);
        assert_eq!(moves(&mut f, &mut at, 200, 40), Level::NoMovement, "there is nothing more to lose");
    }

    #[test]
    fn single_late_pictures_and_breaks_dont_count() {
        let mut at = Instant::now();
        let mut f = Fit::new(at);
        at += Duration::from_secs(2);
        for n in 0..600 {
            at += Duration::from_millis(if n % 5 == 0 { 40 } else { 17 });
            f.picture(at, SCREEN, true);
        }
        assert_eq!(f.level(), Level::Everything, "one in five");
        for _ in 0..200 {
            // Two pictures, then nothing for a second: somebody types.
            at += Duration::from_secs(1);
            f.picture(at, SCREEN, true);
            at += SCREEN;
            f.picture(at, SCREEN, false);
        }
        assert_eq!(f.level(), Level::Everything);
    }

    #[test]
    fn later_it_tries_again_but_less_and_less_often() {
        let mut at = Instant::now();
        let mut f = Fit::new(at);
        at += Duration::from_secs(2);
        moves(&mut f, &mut at, 50, 40);
        at += TRY_AGAIN;
        assert_eq!(moves(&mut f, &mut at, 5, 17), Level::Everything);
        assert_eq!(moves(&mut f, &mut at, 50, 40), Level::NoLiveGlass);
        at += TRY_AGAIN;
        assert_eq!(moves(&mut f, &mut at, 5, 17), Level::NoLiveGlass, "not so soon again");
        at += TRY_AGAIN * 3;
        assert_eq!(moves(&mut f, &mut at, 5, 17), Level::Everything);
    }

    #[test]
    fn without_a_graphics_chip_the_glass_stays_simple() {
        let mut at = Instant::now();
        let mut f = Fit::new(at);
        f.no_graphics_chip();
        assert_eq!(f.level(), Level::NoLiveGlass);
        at += TRY_AGAIN * 5;
        assert_eq!(moves(&mut f, &mut at, 100, 17), Level::NoLiveGlass);
    }
}
