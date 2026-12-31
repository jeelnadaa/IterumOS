// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a euro is worth. The bank says it once a day, so it asks every six hours, and shows the last rate it
//! knows when there is no internet.

use iterum_kit::{Addon, Event, Item, View, addon, fetch, keep, kept};

const OTHERS: [&str; 8] = ["USD", "GBP", "CHF", "JPY", "INR", "CNY", "BRL", "PLN"];

#[derive(Default)]
struct Rate {
    to: String,
}

/// The number behind `"USD":` in the answer.
fn rate(answer: &str, to: &str) -> Option<f64> {
    serde_json::from_str::<serde_json::Value>(answer).ok()?["rates"][to].as_f64()
}

impl Addon for Rate {
    fn event(&mut self, e: Event) -> View {
        match e {
            Event::Start { .. } => self.to = kept("to").unwrap_or_else(|| "USD".into()),
            Event::Click(to) => {
                let _ = keep("to", &to);
                self.to = to;
            }
            Event::Tick => {}
        }
        let new = fetch(&format!("https://api.frankfurter.dev/v1/latest?symbols={}", self.to))
            .and_then(|a| rate(&a, &self.to).ok_or("No rate".into()));
        let key = format!("rate-{}", self.to);
        let (text, tip) = match &new {
            Ok(r) => {
                let _ = keep(&key, &format!("{r:.3}"));
                (format!("€1 = {r:.3} {}", self.to), format!("One euro is {r:.3} {}", self.to))
            }
            Err(e) => kept(&key).map_or_else(
                || ("€ ?".into(), format!("No exchange rate: {e}")),
                |r| (format!("€1 = {r} {}", self.to), format!("One euro was {r} {} the last time", self.to)),
            ),
        };
        let menu = OTHERS.iter().map(|c| Item { on: *c == self.to, ..Item::new(*c, *c) }).collect();
        View { text, tip, menu, ..View::default() }.again_in(if new.is_ok() { 6 * 3600 } else { 600 })
    }
}

addon!(Rate);

#[cfg(test)]
mod tests {
    #[test]
    fn the_answer_of_the_bank() {
        let a = r#"{"amount":1.0,"base":"EUR","date":"2026-12-31","rates":{"USD":1.1012}}"#;
        assert_eq!((super::rate(a, "USD"), super::rate(a, "GBP"), super::rate("x", "USD")), (Some(1.1012), None, None));
    }
}
