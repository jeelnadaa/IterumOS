// SPDX-License-Identifier: GPL-3.0-or-later
//! What every IterumOS window shares.
//!
//! * [`Live`] gives a program its settings and tells it when they change.
//! * [`theme`] makes GTK look like the chosen theme, and follows changes.
//! * [`head`] is the top row, which has room for the window's buttons.
//! * [`controls`] turns a setting from the schema into something to click.

mod about;
pub mod alone;
pub mod controls;
mod fit;
pub mod fold;
pub mod head;
pub mod inside;
pub mod keys;
pub mod kvantum;
pub mod live;
pub mod mini;
pub mod others;
pub mod own_css;
pub mod parts;
mod pictures;
mod program;
pub mod readable;
pub mod records;
pub mod send;
pub mod theme;
pub mod touch_keys;
pub mod try_on;

pub use iterum_components::tr_later;
pub use iterum_schema::Value;
pub use live::Live;

/// Text in the user's language. The English text is the key.
pub fn tr(text: &str) -> String {
    let t = gettextrs::gettext(text);
    fit::ours(&t);
    t
}

/// A sentence of a service that speaks English. A name in quotation marks stays as it is.
pub fn tr_told(text: &str) -> String {
    let known = tr(text);
    if known != text {
        return known;
    }
    let part = text.find('"').and_then(|a| Some((a + 1, text.rfind('"').filter(|b| *b > a)?)));
    let Some((a, b)) = part else { return known };
    let general = format!("{}{{}}{}", &text[..a], &text[b..]);
    let there = tr(&general);
    if there == general { known } else { there.replacen("{}", &text[a..b], 1) }
}

/// Text with one number in it, written as `{}`.
pub fn tr_n(one: &str, many: &str, n: u32) -> String {
    gettextrs::ngettext(one, many, n).replace("{}", &n.to_string())
}

/// Call once at the start of a program.
pub fn start(app_id: &str) -> Live {
    gettextrs::setlocale(gettextrs::LocaleCategory::LcAll, "");
    // TEXTDOMAINDIR is what gettext's own tools use. The tests have their texts elsewhere.
    let folder = std::env::var("TEXTDOMAINDIR").unwrap_or_else(|_| "/usr/share/locale".into());
    let _ = gettextrs::bindtextdomain("iterum", folder);
    let _ = gettextrs::bind_textdomain_codeset("iterum", "UTF-8");
    let _ = gettextrs::textdomain("iterum");
    gtk::glib::set_prgname(Some(app_id));
    fit::watch();
    iterum_config::set_evening(|| gtk::glib::DateTime::now_local().is_ok_and(|t| !(7..19).contains(&t.hour())));
    Live::start_for(app_id)
}
