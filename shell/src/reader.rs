// SPDX-License-Identifier: GPL-3.0-or-later
//! Starts and ends the screen reader as the setting says. The compositor gives it the keys it asks for, see
//! `compositor/src/reader.rs`.

use std::cell::RefCell;
use std::process::{Child, Stdio};

use iterum_components::ScreenReader;
use iterum_schema::Value;
use iterum_ui::tr;

use crate::shell;

thread_local! {
    static RUNS: RefCell<Option<Child>> = const { RefCell::new(None) };
}

pub fn start() {
    follow();
    // It lives as long as the shell.
    std::mem::forget(shell().live.on_change(|changed| {
        if changed.contains(&"screen-reader") {
            if shell().live.get::<ScreenReader>().enabled {
                iterum_ui::alone::listen_again();
            }
            follow();
        }
    }));
}

pub fn toggle() {
    let on = shell().live.get::<ScreenReader>().enabled;
    if let Err(e) = shell().live.set("screen-reader", "enabled", Some(Value::Bool(!on))) {
        eprintln!("The screen reader can't be switched: {e}");
    }
}

fn follow() {
    let on = shell().live.get::<ScreenReader>().enabled;
    let old = RUNS.take();
    if on {
        if let Some(mut c) = old
            && c.try_wait().is_ok_and(|e| e.is_none())
        {
            RUNS.set(Some(c));
            return;
        }
        // One that runs already, such as from before the bar started again, gives way.
        let r = iterum_ui::alone::command("orca").arg("--replace").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        match r {
            Ok(c) => RUNS.set(Some(c)),
            Err(e) => shell().notes.say("dialog-warning", &tr("The screen reader doesn't start"), &e.to_string(), &[], |_| {}),
        }
    } else if let Some(mut c) = old {
        let _ = c.kill();
        std::thread::spawn(move || c.wait());
    }
}
