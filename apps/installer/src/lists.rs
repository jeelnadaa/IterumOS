// SPDX-License-Identifier: GPL-3.0-or-later
//! Languages, keyboards and time zones to choose from.

/// Language code, its own name, the usual keyboard and time zone.
pub const LANGUAGES: [(&str, &str, &str, &str); 46] = [
    ("en_US", "English (United States)", "us", "America/New_York"),
    ("en_GB", "English (United Kingdom)", "gb", "Europe/London"),
    ("en_IN", "English (India)", "in", "Asia/Kolkata"),
    ("en_AU", "English (Australia)", "us", "Australia/Sydney"),
    ("en_CA", "English (Canada)", "us", "America/Toronto"),
    ("ar_EG", "العربية", "ara", "Africa/Cairo"),
    ("bg_BG", "Български", "bg", "Europe/Sofia"),
    ("bn_BD", "বাংলা", "bd", "Asia/Dhaka"),
    ("ca_ES", "Català", "es", "Europe/Madrid"),
    ("cs_CZ", "Čeština", "cz", "Europe/Prague"),
    ("da_DK", "Dansk", "dk", "Europe/Copenhagen"),
    ("de_AT", "Deutsch (Österreich)", "de", "Europe/Vienna"),
    ("de_CH", "Deutsch (Schweiz)", "ch", "Europe/Zurich"),
    ("de_DE", "Deutsch", "de", "Europe/Berlin"),
    ("el_GR", "Ελληνικά", "gr", "Europe/Athens"),
    ("es_ES", "Español", "es", "Europe/Madrid"),
    ("es_MX", "Español (México)", "latam", "America/Mexico_City"),
    ("et_EE", "Eesti", "ee", "Europe/Tallinn"),
    ("fa_IR", "فارسی", "ir", "Asia/Tehran"),
    ("fi_FI", "Suomi", "fi", "Europe/Helsinki"),
    ("fr_CA", "Français (Canada)", "ca", "America/Montreal"),
    ("fr_FR", "Français", "fr", "Europe/Paris"),
    ("gu_IN", "ગુજરાતી", "in", "Asia/Kolkata"),
    ("he_IL", "עברית", "il", "Asia/Jerusalem"),
    ("hi_IN", "हिन्दी", "in", "Asia/Kolkata"),
    ("hr_HR", "Hrvatski", "hr", "Europe/Zagreb"),
    ("hu_HU", "Magyar", "hu", "Europe/Budapest"),
    ("id_ID", "Bahasa Indonesia", "us", "Asia/Jakarta"),
    ("it_IT", "Italiano", "it", "Europe/Rome"),
    ("ja_JP", "日本語", "jp", "Asia/Tokyo"),
    ("ko_KR", "한국어", "kr", "Asia/Seoul"),
    ("lt_LT", "Lietuvių", "lt", "Europe/Vilnius"),
    ("nb_NO", "Norsk bokmål", "no", "Europe/Oslo"),
    ("nl_NL", "Nederlands", "us", "Europe/Amsterdam"),
    ("pl_PL", "Polski", "pl", "Europe/Warsaw"),
    ("pt_BR", "Português (Brasil)", "br", "America/Sao_Paulo"),
    ("pt_PT", "Português", "pt", "Europe/Lisbon"),
    ("ro_RO", "Română", "ro", "Europe/Bucharest"),
    ("ru_RU", "Русский", "ru", "Europe/Moscow"),
    ("sk_SK", "Slovenčina", "sk", "Europe/Bratislava"),
    ("sv_SE", "Svenska", "se", "Europe/Stockholm"),
    ("ta_IN", "தமிழ்", "in", "Asia/Kolkata"),
    ("th_TH", "ไทย", "th", "Asia/Bangkok"),
    ("tr_TR", "Türkçe", "tr", "Europe/Istanbul"),
    ("uk_UA", "Українська", "ua", "Europe/Kyiv"),
    ("zh_CN", "简体中文", "cn", "Asia/Shanghai"),
];

/// Keyboard layouts and what they are called, from the list that comes with the system.
pub fn keyboards(text: &str) -> Vec<(String, String)> {
    let mut on = false;
    let mut all: Vec<(String, String)> = Vec::new();
    for l in text.lines() {
        if let Some(head) = l.strip_prefix('!') {
            on = head.trim() == "layout";
        } else if on && let Some((code, name)) = l.trim().split_once(char::is_whitespace) {
            all.push((code.into(), name.trim().into()));
        }
    }
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}

/// Time zones by name, from the system's own list.
pub fn zones(text: &str) -> Vec<String> {
    let mut all: Vec<String> = text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').nth(2)).map(Into::into).collect();
    all.push("UTC".into());
    all.sort();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let k = keyboards(
            "! model\n  pc105 Generic\n\n! layout\n  us              English (US)\n  de              German\n\n! variant\n  nodeadkeys      de: German (no dead keys)\n",
        );
        assert_eq!(k, [("us".into(), "English (US)".into()), ("de".into(), "German".into())]);
        assert_eq!(
            zones("# x\nDE,DK\t+5230+01322\tEurope/Berlin\tmost\nIN\t+2232+08822\tAsia/Kolkata\n"),
            ["Asia/Kolkata", "Europe/Berlin", "UTC"]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_language_has_a_real_keyboard_and_time_zone() {
        let k = keyboards(&std::fs::read_to_string("/usr/share/X11/xkb/rules/base.lst").unwrap());
        for (code, _, keyboard, zone) in LANGUAGES {
            assert!(k.iter().any(|(c, _)| c == keyboard), "{code}: keyboard {keyboard}");
            assert!(std::path::Path::new("/usr/share/zoneinfo").join(zone).exists(), "{code}: zone {zone}");
            assert!(std::path::Path::new("/usr/share/i18n/locales").join(code).exists(), "{code}");
        }
    }
}
