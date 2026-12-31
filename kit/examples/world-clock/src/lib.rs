// SPDX-License-Identifier: MIT OR Apache-2.0
//! The time somewhere else. It needs no rights: the time is no secret, and what it keeps is its own.

use iterum_kit::{Addon, Event, Item, View, addon, keep, kept, time};

const PLACES: [(&str, &str); 10] = [
    ("America/Los_Angeles", "Los Angeles"),
    ("America/New_York", "New York"),
    ("America/Sao_Paulo", "São Paulo"),
    ("Europe/London", "London"),
    ("Europe/Berlin", "Berlin"),
    ("Africa/Nairobi", "Nairobi"),
    ("Asia/Kolkata", "Mumbai"),
    ("Asia/Shanghai", "Shanghai"),
    ("Asia/Tokyo", "Tokyo"),
    ("Australia/Sydney", "Sydney"),
];

#[derive(Default)]
struct Clock {
    zone: String,
}

impl Addon for Clock {
    fn event(&mut self, e: Event) -> View {
        match e {
            Event::Start { .. } => self.zone = kept("zone").unwrap_or_else(|| "Asia/Tokyo".into()),
            Event::Click(zone) => {
                // If it can't be kept, it still counts until the PC is switched off.
                let _ = keep("zone", &zone);
                self.zone = zone;
            }
            Event::Tick => {}
        }
        let name = PLACES.iter().find(|p| p.0 == self.zone).map_or(self.zone.as_str(), |p| p.1);
        let now = |format: &str, zone: &str| time(format, zone).unwrap_or_default();
        let menu = PLACES
            .iter()
            .map(|(zone, name)| Item { about: now("%H:%M, %A", zone), on: *zone == self.zone, ..Item::new(*zone, *name) })
            .collect();
        // Exactly when the minute changes.
        let left = 60 - now("%S", "").parse().unwrap_or(0).min(59);
        View {
            icon: "preferences-system-time-symbolic".into(),
            text: format!("{name} {}", now("%H:%M", &self.zone)),
            menu,
            ..View::default()
        }
        .again_in(left)
    }
}

addon!(Clock);
