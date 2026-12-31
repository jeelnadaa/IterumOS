// SPDX-License-Identifier: GPL-3.0-or-later
//! The colours of the whole screen: warmer in the evening, and filters for people who see colours differently.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warm {
    /// Colours stay as they are.
    Never,
    /// Between the two times below.
    Evening,
    /// All day.
    Always,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Every colour as it is.
    None,
    /// For people who hardly see red.
    Red,
    /// For people who hardly see green. The most common one.
    Green,
    /// For people who hardly see blue.
    Blue,
    /// No colours at all.
    Grey,
    /// Dark becomes light and light becomes dark.
    Inverted,
}

/// Warmer colours in the evening, and filters for people who see colours differently.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look", title = "Screen colours")]
pub struct ScreenColors {
    /// When the screen shows less blue light.
    #[setting(default = Warm::Never)]
    pub warm: Warm,
    /// How warm it becomes. 100 is like a candle.
    #[setting(default = 45u32, range = 5..=100, unit = "%")]
    pub warmth: u32,
    /// When the evening begins. It becomes warmer slowly, over half an hour.
    #[setting(default = "20:00")]
    pub from: String,
    /// When it ends.
    #[setting(default = "7:00")]
    pub until: String,
    /// Changes colours that are hard to tell apart.
    #[setting(default = Filter::None)]
    pub filter: Filter,
}

/// What becomes of each colour: three rows for red, green and blue, and what is added in the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub rows: [[f32; 3]; 3],
    pub add: f32,
}

/// How people without one kind of cones see colours: Machado, Oliveira and Fernandes, 2009.
const NO_RED: [[f32; 3]; 3] = [[0.152_286, 1.052_583, -0.204_868], [0.114_503, 0.786_281, 0.099_216], [-0.003_882, -0.048_116, 1.051_998]];
const NO_GREEN: [[f32; 3]; 3] = [[0.367_322, 0.860_646, -0.227_968], [0.280_085, 0.672_501, 0.047_413], [-0.011_820, 0.042_940, 0.968_881]];
const NO_BLUE: [[f32; 3]; 3] = [[1.255_528, -0.076_749, -0.178_779], [-0.078_411, 0.930_809, 0.147_602], [0.004_733, 0.691_367, 0.303_900]];

/// What is lost goes to the colours that are seen.
fn help(seen: [[f32; 3]; 3], moved: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let one = |r: usize, c: usize| f32::from(u8::from(r == c));
    std::array::from_fn(|r| std::array::from_fn(|c| one(r, c) + (0..3).map(|k| moved[r][k] * (one(k, c) - seen[k][c])).sum::<f32>()))
}

/// Minutes after midnight.
fn minutes(t: &str) -> Option<u32> {
    let (h, m) = t.split_once(':')?;
    Some(h.trim().parse::<u32>().ok()? * 60 + m.trim().parse::<u32>().ok()?).filter(|t| *t < 1440)
}

impl ScreenColors {
    /// How warm it is at a time of the day, from 0 to 1.
    fn share(&self, now: u32) -> f32 {
        let full = self.warmth.min(100) as f32 / 100.0;
        match self.warm {
            Warm::Never => 0.0,
            Warm::Always => full,
            Warm::Evening => {
                let (Some(from), Some(until)) = (minutes(&self.from), minutes(&self.until)) else { return 0.0 };
                let (long, since) = ((until + 1440 - from) % 1440, (now + 1440 - from) % 1440);
                if since >= long { 0.0 } else { full * ((since + 1) as f32 / 30.0).min(1.0) }
            }
        }
    }

    /// `None` when nothing changes, so that nothing has to be calculated. `now` is in minutes after midnight.
    pub fn tone(&self, now: u32) -> Option<Tone> {
        let share = self.share(now);
        if share == 0.0 && self.filter == Filter::None {
            return None;
        }
        let one = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let (mut rows, mut add) = match self.filter {
            Filter::None => (one, 0.0),
            Filter::Red => (help(NO_RED, [[0.0; 3], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]]), 0.0),
            Filter::Green => (help(NO_GREEN, [[0.0; 3], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]]), 0.0),
            Filter::Blue => (help(NO_BLUE, [[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0; 3]]), 0.0),
            Filter::Grey => ([[0.2126, 0.7152, 0.0722]; 3], 0.0),
            Filter::Inverted => (one.map(|r| r.map(|x: f32| -x)), 1.0),
        };
        // White of 6500 K down to 1900 K, in shares of red, green and blue.
        let warm = [1.0, 1.0 - 0.48 * share, 1.0 - 0.95 * share];
        if add == 0.0 {
            for (row, w) in rows.iter_mut().zip(warm) {
                *row = row.map(|x| x * w);
            }
        } else if share > 0.0 {
            // 1 - c, times w, can't be written with one number for all three. Warm wins less there.
            add = 1.0;
        }
        Some(Tone { rows, add })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn see(t: &Tone, c: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|r| ((0..3).map(|k| t.rows[r][k] * c[k]).sum::<f32>() + t.add).clamp(0.0, 1.0))
    }

    fn set(warm: Warm, filter: Filter) -> ScreenColors {
        ScreenColors { warm, filter, ..ScreenColors::default() }
    }

    #[test]
    fn evening_comes_slowly_and_ends_in_the_morning() {
        let s = set(Warm::Evening, Filter::None);
        assert!(s.tone(12 * 60).is_none() && s.tone(20 * 60 - 1).is_none() && s.tone(7 * 60).is_none());
        let blue = |now| see(&s.tone(now).unwrap(), [1.0; 3])[2];
        assert!(blue(20 * 60) > 0.97 && blue(20 * 60 + 15) < blue(20 * 60) && blue(21 * 60) < 0.6);
        assert_eq!(blue(21 * 60), blue(3 * 60), "midnight changes nothing");
        assert!(ScreenColors { from: "x".into(), ..s }.tone(21 * 60).is_none(), "a time nobody can read");
    }

    #[test]
    fn filters_leave_white_and_grey_alone() {
        for f in [Filter::Red, Filter::Green, Filter::Blue, Filter::Grey] {
            let t = set(Warm::Never, f).tone(0).unwrap();
            for g in [0.0, 0.5, 1.0] {
                assert!(see(&t, [g; 3]).iter().all(|x| (x - g).abs() < 0.01), "{f:?} {g}: {:?}", see(&t, [g; 3]));
            }
        }
    }

    #[test]
    fn filters_make_a_difference_that_can_be_seen() {
        // How far apart two colours are for somebody who lacks the cones, with the filter and without.
        let far = |sim: &[[f32; 3]; 3], a: [f32; 3], b: [f32; 3]| {
            let look = |c: [f32; 3]| see(&Tone { rows: *sim, add: 0.0 }, c);
            look(a).iter().zip(look(b)).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt()
        };
        for (f, sim, a, b) in
            [(Filter::Red, NO_RED, [0.8, 0.3, 0.2], [0.4, 0.45, 0.2]), (Filter::Green, NO_GREEN, [0.8, 0.4, 0.2], [0.55, 0.6, 0.2])]
        {
            let t = set(Warm::Never, f).tone(0).unwrap();
            let (with, without) = (far(&sim, see(&t, a), see(&t, b)), far(&sim, a, b));
            assert!(with > without * 1.2, "{f:?}: {without} became {with}");
        }
    }

    #[test]
    fn filters_help_with_most_colours() {
        // Every pair of a grid that is clearly different for others, and hardly for somebody without the cones.
        let steps = [0.05, 0.23, 0.41, 0.59, 0.77, 0.95];
        let mut grid: Vec<[f32; 3]> = Vec::new();
        for (r, g) in steps.iter().flat_map(|r| steps.map(|g| (*r, g))) {
            grid.extend(steps.map(|b| [r, g, b]));
        }
        let far = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
        for (f, sim) in [(Filter::Red, NO_RED), (Filter::Green, NO_GREEN), (Filter::Blue, NO_BLUE)] {
            let (t, sim) = (set(Warm::Never, f).tone(0).unwrap(), Tone { rows: sim, add: 0.0 });
            let (mut all, mut better) = (0, 0);
            for (a, b) in grid.iter().flat_map(|a| grid.iter().map(move |b| (*a, *b))).filter(|(a, b)| far(*a, *b) > 0.35) {
                let before = far(see(&sim, a), see(&sim, b));
                if before < 0.15 {
                    all += 1;
                    better += usize::from(far(see(&sim, see(&t, a)), see(&sim, see(&t, b))) > before);
                }
            }
            assert!(all > 50 && better * 100 > all * 90, "{f:?}: {better} of {all}");
        }
    }

    #[test]
    fn inverted_is_the_opposite() {
        assert_eq!(see(&set(Warm::Never, Filter::Inverted).tone(0).unwrap(), [1.0, 0.0, 0.25]), [0.0, 1.0, 0.75]);
    }
}
