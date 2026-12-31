// SPDX-License-Identifier: GPL-3.0-or-later
//! What every IterumOS window shares.
//!
//! * [`Live`] gives a program its settings and tells it when they change.
//! * [`theme`] makes GTK look like the chosen theme, and follows changes.
//! * [`controls`] turns a setting from the schema into something to click.

pub mod controls;
pub mod live;
pub mod records;
pub mod theme;

pub use iterum_schema::Value;
pub use live::Live;

/// Text in the user's language. The English text is the key.
pub fn tr(text: &str) -> String {
    gettextrs::gettext(text)
}

/// Text with one number in it, written as `{}`.
pub fn tr_n(one: &str, many: &str, n: u32) -> String {
    gettextrs::ngettext(one, many, n).replace("{}", &n.to_string())
}

/// Call once at the start of a program.
pub fn start(app_id: &str) -> Live {
    gettextrs::setlocale(gettextrs::LocaleCategory::LcAll, "");
    let _ = gettextrs::bindtextdomain("iterum", "/usr/share/locale");
    let _ = gettextrs::bind_textdomain_codeset("iterum", "UTF-8");
    let _ = gettextrs::textdomain("iterum");
    gtk::glib::set_prgname(Some(app_id));
    Live::start()
}
