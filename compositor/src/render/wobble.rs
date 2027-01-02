// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows that sway when they are dragged. Sixteen points hang on springs: on their own place, and on each other. No
//! graphics here, only how they move.

use std::time::Duration;

const SIDE: usize = 4;

/// How soft it is, as the user has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soft {
    /// How far a point stays behind. 1 is all of it.
    pub strength: f64,
    pub stiffness: f64,
    /// 1 stops without going back and forth.
    pub damping: f64,
}

#[derive(Clone, Debug)]
pub struct Wobble {
    /// How far each point is out of its place, and how fast it moves. Row by row.
    off: [[f64; 2]; SIDE * SIDE],
    speed: [[f64; 2]; SIDE * SIDE],
    last: Duration,
}

impl Wobble {
    pub fn new(now: Duration) -> Self {
        Self { off: Default::default(), speed: Default::default(), last: now }
    }

    /// The window was moved. Where it is held it goes along at once, and the rest comes after.
    /// `held` is a share of its width and height.
    pub fn pull(&mut self, by: (f64, f64), held: (f64, f64), soft: Soft, most: f64) {
        for (i, o) in self.off.iter_mut().enumerate() {
            let at = ((i % SIDE) as f64 / 3.0, (i / SIDE) as f64 / 3.0);
            let far = ((at.0 - held.0).powi(2) + (at.1 - held.1).powi(2)).sqrt();
            let stays = (1.0 - (-3.0 * far * far).exp()) * soft.strength;
            o[0] = (o[0] - by.0 * stays).clamp(-most, most);
            o[1] = (o[1] - by.1 * stays).clamp(-most, most);
        }
    }

    /// Goes on until now. False once it is at rest again.
    pub fn step(&mut self, now: Duration, soft: Soft) -> bool {
        // After a pause it doesn't jump.
        let mut left = now.saturating_sub(self.last).as_secs_f64().min(0.1);
        self.last = now;
        let own = 190.0 * soft.stiffness;
        let others = 420.0 * soft.stiffness;
        let brake = 2.0 * own.sqrt() * soft.damping;
        while left > 0.0 {
            // Short steps, or stiff springs would throw it away.
            let dt = left.min(0.004);
            left -= dt;
            let before = self.off;
            for i in 0..SIDE * SIDE {
                let (x, y) = (i % SIDE, i / SIDE);
                let beside = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < SIDE).then_some(i + 1),
                    (y > 0).then(|| i - SIDE),
                    (y + 1 < SIDE).then_some(i + SIDE),
                ];
                let n = beside.iter().flatten().count() as f64;
                for k in 0..2 {
                    let middle = beside.iter().flatten().map(|b| before[*b][k]).sum::<f64>() / n;
                    let force = -own * before[i][k] + others * (middle - before[i][k]) - brake * self.speed[i][k];
                    self.speed[i][k] += force * dt;
                    self.off[i][k] += self.speed[i][k] * dt;
                }
            }
        }
        self.most() > 0.35 || self.speed.iter().flatten().any(|s| s.abs() > 6.0)
    }

    /// How far the point is out of its place that is furthest.
    pub fn most(&self) -> f64 {
        self.off.iter().flatten().fold(0.0, |m, o| m.max(o.abs()))
    }

    /// The same for the graphics chip: across and down, column by column, as shares of a picture of this size.
    pub fn for_shader(&self, width: f64, height: f64) -> ([f32; 16], [f32; 16]) {
        let of = |k: usize, size: f64| std::array::from_fn(|i| (self.off[(i % SIDE) * SIDE + i / SIDE][k] / size) as f32);
        (of(0, width), of(1, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOFT: Soft = Soft { strength: 1.0, stiffness: 1.0, damping: 0.35 };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn it_stays_behind_sways_and_comes_to_rest() {
        let mut w = Wobble::new(ms(0));
        // Held at the top left corner and pulled to the right.
        for i in 1..=10 {
            w.pull((12.0, 0.0), (0.0, 0.0), SOFT, 200.0);
            assert!(w.step(ms(i * 16), SOFT));
        }
        assert!(w.off[0][0].abs() < w.off[15][0].abs() * 0.5, "the held corner goes along, the far one stays behind: {:?}", w.off);
        assert!(w.off[15][0] < -15.0 && w.off[15][1].abs() < 1e-9);
        // It swings past its place at least once, and then it rests.
        let (mut past, mut end) = (false, None);
        for i in 11..400 {
            let moves = w.step(ms(i * 16), SOFT);
            past |= w.off[15][0] > 1.0;
            if !moves {
                end = Some(i);
                break;
            }
        }
        assert!(past, "it never swung back");
        assert!(end.is_some_and(|e| e < 150), "it rests within two and a half seconds: {end:?}");
    }

    #[test]
    fn no_setting_throws_it_away() {
        for stiffness in [0.2, 1.0, 5.0] {
            for damping in [0.05, 0.5, 1.0] {
                let soft = Soft { strength: 2.0, stiffness, damping };
                let mut w = Wobble::new(ms(0));
                for i in 1..2000u64 {
                    if i < 1000 {
                        w.pull((if i % 20 < 10 { 90.0 } else { -90.0 }, 40.0), (0.5, 0.0), soft, 160.0);
                    }
                    // A slow PC draws seldom, and a picture can also take very long.
                    w.step(ms(i * if i % 50 == 0 { 500 } else { 33 }), soft);
                    assert!(w.most() < 600.0 && w.most().is_finite(), "{soft:?} {i}: {}", w.most());
                }
                assert!(w.most() < 1.0, "{soft:?}: it doesn't rest, {}", w.most());
            }
        }
    }

    #[test]
    fn the_graphics_chip_gets_columns() {
        let mut w = Wobble::new(ms(0));
        // The second point of the first row, and the first of the third row.
        (w.off[1], w.off[8]) = ([10.0, 0.0], [0.0, 30.0]);
        let (across, down) = w.for_shader(100.0, 300.0);
        assert_eq!((across[4], across.iter().filter(|a| **a != 0.0).count()), (0.1, 1), "column 1, row 0");
        assert_eq!((down[2], down.iter().filter(|a| **a != 0.0).count()), (0.1, 1), "column 0, row 2");
    }
}
