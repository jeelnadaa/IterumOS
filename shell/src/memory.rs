// SPDX-License-Identifier: GPL-3.0-or-later
//! Says which program was ended because the memory was full. `earlyoom` ends it and tells the system bus.
//! Without a word, it would look as if the program had crashed.

use gtk::gio;
use iterum_ui::tr;

use crate::shell;

/// "Killing process 1234 firefox" and the like. Anybody on this PC could send the signal, so only a short plain
/// name is taken from it.
fn name(text: &str) -> Option<String> {
    let mut words = text.split_whitespace().skip_while(|w| *w != "process").skip(1);
    let pid = words.next()?;
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let rest: String = words.next()?.chars().filter(|c| c.is_alphanumeric() || "-_.".contains(*c)).take(40).collect();
    (!rest.is_empty()).then_some(rest)
}

pub fn start() {
    gtk::glib::spawn_future_local(async {
        // Without a system bus nobody would send anything.
        let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else { return };
        // It lives as long as the shell.
        std::mem::forget(bus.subscribe_to_signal(
            None,
            Some("net.nuetzlich.SystemNotifications"),
            Some("Notify"),
            None,
            None,
            gio::DBusSignalFlags::NONE,
            |s| {
                let texts: Vec<String> = s.parameters.iter().filter_map(|v| v.get::<String>()).collect();
                if let Some(n) = texts.iter().find_map(|t| name(t)) {
                    let title = format!("{n} {}", tr("was ended, because the memory was full"));
                    shell().notes.say(
                        "dialog-warning",
                        &title,
                        &tr("It used the most. Close something you don't need before you open it again."),
                        &[],
                        |_| {},
                    );
                }
            },
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn who_was_ended() {
        assert_eq!(name("Low memory! Killing process 1234 firefox").as_deref(), Some("firefox"));
        assert_eq!(name("Low memory! Killing process 1 <b>x</b>").as_deref(), Some("bxb"));
        assert_eq!(name("earlyoom"), None);
        assert_eq!(name("process x y"), None);
    }
}
