// SPDX-License-Identifier: GPL-3.0-or-later
//! The calendar and clocks of other places.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstDay {
    /// As it is usual where your language is spoken.
    Auto,
    /// Monday.
    Monday,
    /// Sunday.
    Sunday,
    /// Saturday.
    Saturday,
}

/// The clock of one place.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Place {
    /// The place, such as Asia/Tokyo.
    #[setting(positional, identity)]
    pub zone: String,
    /// What you call it, such as Grandma. Empty shows the name of the city.
    #[setting(child, default = "")]
    pub label: String,
}

/// The calendar behind the clock on the bar, and the time in other places.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop", title = "Clocks and calendar")]
pub struct Clocks {
    /// The day a week begins with.
    #[setting(default = FirstDay::Auto)]
    pub first_day: FirstDay,
    /// Shows the number of each week.
    #[setting(default = false)]
    pub week_numbers: bool,
    /// Places whose time is shown under the calendar.
    #[setting(node = "place", records)]
    pub places: Vec<Place>,
}

impl Place {
    /// What stands beside its time.
    pub fn title(&self) -> String {
        if self.label.is_empty() { self.zone.rsplit('/').next().unwrap_or("").replace('_', " ") } else { self.label.clone() }
    }
}

/// Where a week begins on a Sunday or a Saturday, by the codes of countries. From the CLDR of Unicode; everywhere else it
/// is Monday.
const SUNDAY: &str = "AG AS BD BR BS BT BW BZ CA CO DM DO ET GT GU HK HN ID IL IN JM JP KE KH KR LA MH MM MO MT MX MZ NI NP PA PE PH PK PR PT PY SA SG SV TH TT TW UM US VE VI WS YE ZA ZW";
const SATURDAY: &str = "AE AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY";

impl FirstDay {
    /// How many days after Monday the week begins, for a language such as `de_AT.UTF-8`.
    pub fn after_monday(self, language: &str) -> i32 {
        let country = language.split(['.', '@']).next().unwrap_or("").split('_').nth(1).unwrap_or("");
        let among = |l: &str| !country.is_empty() && l.split(' ').any(|c| c == country);
        match self {
            Self::Monday => 0,
            Self::Saturday => 5,
            Self::Sunday => 6,
            Self::Auto if among(SUNDAY) => 6,
            Self::Auto if among(SATURDAY) => 5,
            Self::Auto => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_begin_as_people_expect() {
        let a = |l| FirstDay::Auto.after_monday(l);
        assert_eq!((a("en_US.UTF-8"), a("de_DE.UTF-8"), a("ar_EG.UTF-8"), a("C"), a("en_GB@euro")), (6, 0, 5, 0, 0));
        assert_eq!(FirstDay::Monday.after_monday("en_US.UTF-8"), 0);
    }

    #[test]
    fn a_place_has_a_name() {
        let p = |zone: &str, label: &str| Place { zone: zone.into(), label: label.into() }.title();
        assert_eq!(p("America/Argentina/Buenos_Aires", ""), "Buenos Aires");
        assert_eq!(p("Asia/Tokyo", "Grandma"), "Grandma");
    }
}
