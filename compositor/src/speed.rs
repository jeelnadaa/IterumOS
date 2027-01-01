// SPDX-License-Identifier: GPL-3.0-or-later
//! How fast the desktop is, measured while it is used (SPEC section 9). `iterumctl speed` shows it.

use std::time::{Duration, Instant};

use iterum_ipc::Speed;

#[derive(Default)]
pub struct Speeds {
    frames: u64,
    late: u64,
    total: Duration,
    worst: Duration,
    /// When a shortcut or command asked the shell for something.
    asked: Option<Instant>,
    /// A menu has its first picture. The next frame shows it.
    arrived: Option<String>,
    menu: Option<(String, Duration)>,
}

impl Speeds {
    /// A frame was drawn. `room` is the time until the screen wanted it.
    pub fn frame(&mut self, took: Duration, room: Duration) {
        self.frames += 1;
        self.total += took;
        self.worst = self.worst.max(took);
        if took > room {
            self.late += 1;
        }
        // Frames before the menu has a picture don't end the wait for it.
        if let Some(name) = self.arrived.take()
            && let Some(asked) = self.asked.take()
        {
            self.menu = Some((name, asked.elapsed()));
        }
    }

    pub fn asked(&mut self) {
        self.asked = Some(Instant::now());
        self.arrived = None;
    }

    pub fn menu_arrived(&mut self, name: &str) {
        if self.asked.is_some() {
            self.arrived = Some(name.trim_start_matches("iterum-").to_string());
        }
    }

    /// Since the last time someone asked.
    pub fn take(&mut self) -> Speed {
        let ms = |d: Duration| (d.as_secs_f64() * 10_000.0).round() / 10.0;
        let s = Speed {
            frames: self.frames,
            late: self.late,
            draw_ms: ms(self.total.checked_div(self.frames as u32).unwrap_or_default()),
            worst_ms: ms(self.worst),
            menu: self.menu.as_ref().map(|(n, _)| n.clone()),
            menu_ms: self.menu.as_ref().map(|(_, d)| ms(*d)),
            effects: String::new(),
        };
        // A menu that is still opening is counted next time.
        *self = Self { asked: self.asked, arrived: self.arrived.take(), ..Self::default() };
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn frames_are_counted_until_asked() {
        let mut s = Speeds::default();
        s.frame(4 * MS, 16 * MS);
        s.frame(20 * MS, 16 * MS);
        let now = s.take();
        assert_eq!((now.frames, now.late, now.draw_ms, now.worst_ms), (2, 1, 12.0, 20.0));
        assert_eq!(s.take().frames, 0, "starts again");
    }

    #[test]
    fn a_menu_counts_from_the_key_to_the_frame_that_shows_it() {
        let mut s = Speeds::default();
        s.menu_arrived("iterum-menu-start");
        s.frame(MS, 16 * MS);
        assert_eq!(s.take().menu, None, "nobody asked for it");
        s.asked();
        s.frame(MS, 16 * MS);
        assert_eq!(s.take().menu, None, "not there yet");
        std::thread::sleep(5 * MS);
        s.menu_arrived("iterum-menu-start");
        s.frame(MS, 16 * MS);
        let now = s.take();
        assert_eq!(now.menu.as_deref(), Some("menu-start"));
        assert!(now.menu_ms.unwrap() >= 5.0, "{now:?}");
    }
}
