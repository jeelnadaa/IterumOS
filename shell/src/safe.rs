// SPDX-License-Identifier: GPL-3.0-or-later
//! Says that the desktop runs without the user's settings, and what to do about it (SPEC section 5.5).

use iterum_ui::tr;

use crate::shell;

pub fn start() {
    if !iterum_config::is_safe() {
        return;
    }
    let buttons = [("files", tr("Show my settings files")), ("out", tr("Log out"))];
    let text = tr(
        "Your own settings are switched off, and nothing in them was changed. After you log out, the desktop tries them again. What you change now lasts until then.",
    );
    shell().notes.say("dialog-warning", &tr("Safe mode"), &text, &buttons, |b| match b {
        "files" => {
            let mut c = iterum_ui::alone::command("iterum-files");
            c.arg(iterum_config::Paths::own());
            crate::apps::spawn(c);
        }
        "out" => crate::small::log_out(),
        _ => {}
    });
}

/// The user's CSS was switched off with the keys for it.
pub fn css_is_off() {
    let buttons = [("on", tr("Turn it on again")), ("edit", tr("Edit it"))];
    let text = tr("The desktop looks as it would without it. Nothing in your files was changed.");
    shell().notes.say("dialog-information", &tr("Your CSS is switched off"), &text, &buttons, |b| match b {
        "on" => {
            if let Err(e) = shell().live.set("theme", "css", Some(iterum_ui::Value::Bool(true))) {
                eprintln!("The CSS can't be turned on: {e}");
            }
        }
        "edit" => shell().open_settings("css"),
        _ => {}
    });
}
