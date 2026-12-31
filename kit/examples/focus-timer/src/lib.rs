// SPDX-License-Identifier: MIT OR Apache-2.0
//! Work for a while, then have a break. When it may not show messages, the bar still says it.

use iterum_kit::{Addon, Event, Item, View, addon, tell, time};

#[derive(Default)]
struct Timer {
    /// When it is over, in seconds since 1970, and whether that is the end of a break.
    end: Option<(u64, bool)>,
    done: Option<&'static str>,
}

fn now() -> u64 {
    time("%s", "").ok().and_then(|t| t.parse().ok()).unwrap_or(0)
}

/// Whole minutes left, rounded up, so that it never says 0 while there is time.
fn minutes(left: u64) -> u64 {
    left.div_ceil(60)
}

impl Addon for Timer {
    fn event(&mut self, e: Event) -> View {
        let now = now();
        if let Event::Click(what) = e {
            self.done = None;
            self.end = match what.as_str() {
                "stop" => None,
                "break" => Some((now + 5 * 60, true)),
                minutes => minutes.parse::<u64>().ok().map(|m| (now + m * 60, false)),
            };
        }
        if let Some((_, pause)) = self.end.filter(|(end, _)| now >= *end) {
            let words = if pause { "The break is over" } else { "Time for a break" };
            let _ = tell(words, "");
            (self.end, self.done) = (None, Some(words));
        }
        let left = self.end.map(|(end, _)| end - now);
        let mut menu: Vec<Item> = ["15", "25", "50"].iter().map(|m| Item::new(*m, format!("Focus for {m} minutes"))).collect();
        menu.push(Item::new("break", "A break of 5 minutes"));
        if left.is_some() {
            menu.push(Item::new("stop", "Stop"));
        }
        let text = left.map(|l| format!("{} min", minutes(l))).or(self.done.map(Into::into)).unwrap_or_default();
        let tip = if text.is_empty() { "Focus timer".into() } else { format!("Focus timer: {text}") };
        View { icon: "starred-symbolic".into(), text, tip, menu, ..View::default() }.again_in(left.map_or(0, |l| (l - 1) % 60 + 1))
    }
}

addon!(Timer);

#[cfg(test)]
mod tests {
    #[test]
    fn it_never_says_zero_too_early() {
        assert_eq!([1, 60, 61, 1500].map(super::minutes), [1, 1, 2, 25]);
    }
}
