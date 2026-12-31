// SPDX-License-Identifier: GPL-3.0-or-later
//! The weather at a place, from Open-Meteo (SPEC section 4).
//!
//! Nothing is asked before the user has named a place. What is sent is the name of the place once,
//! and after that its position: no account, no name of the PC, nothing else.

use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// As the user wrote it.
    pub asked: String,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sky {
    Clear,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

impl Sky {
    /// From the code of the World Meteorological Organization.
    fn from_code(code: u64) -> Self {
        match code {
            0 | 1 => Self::Clear,
            45 | 48 => Self::Fog,
            51..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95..=99 => Self::Storm,
            _ => Self::Cloudy,
        }
    }

    /// In English. The programs translate it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Cloudy => "Cloudy",
            Self::Fog => "Fog",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Storm => "Thunderstorm",
        }
    }

    /// The same as what is to come: "Clear later".
    pub fn later(self) -> &'static str {
        match self {
            Self::Clear => "Clear later",
            Self::Cloudy => "Cloudy later",
            Self::Fog => "Fog later",
            Self::Rain => "Rain later",
            Self::Snow => "Snow later",
            Self::Storm => "Thunderstorm later",
        }
    }

    pub fn icon(self, day: bool) -> &'static str {
        match (self, day) {
            (Self::Clear, true) => "weather-clear-symbolic",
            (Self::Clear, false) => "weather-clear-night-symbolic",
            _ => "weather-overcast-symbolic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    pub place: String,
    pub celsius: f64,
    pub now: Sky,
    /// In the next hours, when it changes.
    pub later: Option<Sky>,
    pub day: bool,
}

impl Weather {
    pub fn degrees(&self, fahrenheit: bool) -> String {
        let t = if fahrenheit { self.celsius * 1.8 + 32.0 } else { self.celsius };
        // There is no "-0".
        format!("{}°", (t.round() as i64))
    }

    pub fn words(&self) -> &'static str {
        self.later.map_or_else(|| self.now.words(), Sky::later)
    }
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn get(url: &str) -> Result<Value, String> {
    let out = Command::new("curl")
        .args(["--silent", "--fail", "--max-time", "15", "--proto", "=https", "--user-agent", "desktop", url])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err("The weather service can't be reached.".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|_| "The weather service answered something else.".into())
}

/// Finds a place by its name.
pub fn find(name: &str) -> Result<Place, String> {
    let v = get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&format=json&name={}", encoded(name.trim())))?;
    place(name, &v).ok_or_else(|| format!("No place called \"{}\" was found.", name.trim()))
}

fn place(asked: &str, v: &Value) -> Option<Place> {
    let p = v.get("results")?.get(0)?;
    // A few hundred metres are close enough for the weather, and tell less about where someone lives.
    let round = |k: &str| Some((p.get(k)?.as_f64()? * 100.0).round() / 100.0);
    Some(Place { asked: asked.into(), name: p.get("name")?.as_str()?.into(), latitude: round("latitude")?, longitude: round("longitude")? })
}

pub fn read(p: &Place) -> Result<Weather, String> {
    let v = get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code,is_day&hourly=weather_code&forecast_hours=6&timezone=auto",
        p.latitude, p.longitude
    ))?;
    weather(&p.name, &v).ok_or_else(|| "The weather service answered something else.".into())
}

fn weather(place: &str, v: &Value) -> Option<Weather> {
    let c = v.get("current")?;
    let now = Sky::from_code(c.get("weather_code")?.as_u64()?);
    let hours: Vec<Sky> = v.get("hourly")?.get("weather_code")?.as_array()?.iter().filter_map(Value::as_u64).map(Sky::from_code).collect();
    // What it is like at the end of the next hours, if it stays like that for two of them.
    let later = match hours.as_slice() {
        [.., a, b] if a == b && *b != now => Some(*b),
        _ => None,
    };
    Some(Weather { place: place.into(), celsius: c.get("temperature_2m")?.as_f64()?, now, later, day: c.get("is_day")?.as_u64()? == 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_read() {
        let v = serde_json::from_str(
            r#"{"current":{"temperature_2m":-0.4,"weather_code":51,"is_day":1},"hourly":{"weather_code":[51,51,3,3,0,0]}}"#,
        )
        .unwrap();
        let w = weather("Oslo", &v).unwrap();
        assert_eq!((w.now, w.later, w.day), (Sky::Rain, Some(Sky::Clear), true));
        assert_eq!((w.words(), w.degrees(false).as_str(), w.degrees(true).as_str()), ("Clear later", "0°", "31°"));
        let same =
            serde_json::from_str(r#"{"current":{"temperature_2m":20,"weather_code":0,"is_day":0},"hourly":{"weather_code":[0,3,1,0]}}"#)
                .unwrap();
        let w = weather("Oslo", &same).unwrap();
        assert_eq!((w.later, w.words(), w.now.icon(w.day)), (None, "Clear", "weather-clear-night-symbolic"));
        assert_eq!(weather("Oslo", &Value::Null), None);
    }

    #[test]
    fn places_are_found_and_kept_rough() {
        let v = serde_json::from_str(r#"{"results":[{"name":"Oslo","latitude":59.91273,"longitude":10.74609}]}"#).unwrap();
        let p = place("oslo", &v).unwrap();
        assert_eq!((p.name.as_str(), p.latitude, p.longitude), ("Oslo", 59.91, 10.75));
        assert_eq!(place("x", &serde_json::json!({})), None);
        assert_eq!(encoded("São Paulo & co"), "S%C3%A3o%20Paulo%20%26%20co");
    }
}
