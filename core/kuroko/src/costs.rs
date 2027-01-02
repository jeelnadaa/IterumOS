// SPDX-License-Identifier: GPL-3.0-or-later
//! What the services cost, by the prices in the settings. Only sums are kept, and nothing of what was said.

use std::collections::BTreeMap;
use std::path::PathBuf;

use iterum_components::{Kuroko, ModelService};

use serde::{Deserialize, Serialize};

/// How many words (tokens) went out and came back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sum {
    pub sent: u64,
    pub received: u64,
    pub money: f64,
}

/// Each day (`2027-01-02`), and there each service.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Costs(pub BTreeMap<String, BTreeMap<String, Sum>>);

pub fn file() -> PathBuf {
    crate::log::folder().join("costs.json")
}

pub fn of(s: &ModelService, u: Usage) -> f64 {
    (u.input as f64 * s.price_sent + u.output as f64 * s.price_received) / 1e6
}

impl Costs {
    pub fn read() -> Self {
        std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn sum(&self, from: &str) -> f64 {
        self.0.iter().filter(|(d, _)| d.starts_with(from)).flat_map(|(_, s)| s.values()).map(|s| s.money).sum()
    }

    fn add(&mut self, day: &str, s: &ModelService, u: Usage) {
        let sum = self.0.entry(day.into()).or_default().entry(s.name.clone()).or_default();
        sum.sent += u.input;
        sum.received += u.output;
        sum.money += of(s, u);
        // Two months are enough for the limit of one.
        while self.0.len() > 62 {
            self.0.pop_first();
        }
    }

    /// Notes what a task cost. Written at once, so that no crash lets a limit be forgotten.
    pub fn note(day: &str, s: &ModelService, u: Usage) -> Result<(), String> {
        let mut all = Self::read();
        all.add(day, s, u);
        let to = file();
        let new = to.with_extension("new");
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(to.parent().unwrap_or(&to))
            .and_then(|()| std::fs::write(&new, text))
            .and_then(|()| std::fs::rename(&new, &to))
            .map_err(|e| format!("{}: {e}", to.display()))
    }

    /// How many words (tokens) a task may still use. Nothing for no limit. An error if nothing is left, or nobody can know.
    /// `day` is today, such as `2027-01-02`.
    pub fn left(&self, day: &str, k: &Kuroko, s: &ModelService, here: bool) -> Result<Option<u64>, String> {
        let limits = [(k.limit_day, day, "today"), (k.limit_month, day.get(..7).unwrap_or_default(), "this month")];
        if here || limits.iter().all(|(l, ..)| *l <= 0.0) {
            return Ok(None);
        }
        let price = s.price_sent.max(s.price_received);
        if price <= 0.0 {
            return Err(format!(
                "There is a limit for the costs, but what \"{}\" costs isn't known. Its price can be entered in Settings.",
                s.name
            ));
        }
        let mut left = f64::INFINITY;
        for (limit, from, when) in limits.into_iter().filter(|(l, ..)| *l > 0.0) {
            let rest = limit - self.sum(from);
            if rest <= 0.0 {
                return Err(format!("The limit for {when} is reached, so nothing more is sent."));
            }
            left = left.min(rest);
        }
        // By the dearer of both prices, so that it is never more than allowed.
        Ok(Some((left / price * 1e6) as u64))
    }
}

#[cfg(test)]
mod tests {
    use iterum_schema::Component;

    use super::*;

    #[test]
    fn a_limit_is_a_limit() {
        const DAY: &str = "2027-01-02";
        let mut s = ModelService::from_values(&iterum_schema::Values::default());
        s.name = "a".into();
        let mut k = Kuroko::from_values(&iterum_schema::Values::default());
        let mut c = Costs::default();
        assert_eq!(c.left(DAY, &k, &s, false), Ok(None));
        k.limit_day = 1.0;
        assert!(c.left(DAY, &k, &s, false).unwrap_err().contains("price"), "a limit without a price would be none");
        assert_eq!(c.left(DAY, &k, &s, true), Ok(None), "this PC costs nothing");
        (s.price_sent, s.price_received) = (2.0, 10.0);
        assert_eq!(c.left(DAY, &k, &s, false), Ok(Some(100_000)));
        c.add(DAY, &s, Usage { input: 100_000, output: 50_000 });
        assert_eq!(c.left(DAY, &k, &s, false).unwrap(), Some(30_000));
        c.add(DAY, &s, Usage { input: 0, output: 40_000 });
        assert!(c.left(DAY, &k, &s, false).unwrap_err().contains("today"));
        k.limit_day = 0.0;
        k.limit_month = 1.05;
        assert!(c.left(DAY, &k, &s, false).unwrap_err().contains("this month"));
        for d in 0..100 {
            c.add(&format!("2001-{d:03}"), &s, Usage::default());
        }
        assert_eq!(c.0.len(), 62);
        assert!(c.0.contains_key(DAY));
    }
}
