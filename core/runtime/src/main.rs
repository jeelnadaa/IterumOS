// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterum-runtime` runs every add-on that is switched on. The shell starts it when there is one, reads what
//! they show from its output, and writes clicks to its input. Each line is one JSON object.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use iterum_components::Addons;
use iterum_runtime::{Addon, Event, Host, Manifest, Right, manifest};
use serde_json::json;

fn say(line: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // The shell is gone when nobody reads any more.
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

/// Runs one add-on until it fails or the shell ends.
fn run(m: &Manifest, rights: Vec<Right>, told: &Receiver<Event>) -> Result<(), String> {
    let program = std::fs::read(m.program()).map_err(|e| e.to_string())?;
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("There is no home folder.")?);
    let state = iterum_config::Paths::standard().state;
    let name = m.name.clone();
    let host = Host::new(&m.name, rights, home, &state, move |title, text| {
        say(&json!({ "addon": name, "tell": { "title": title, "text": text } }))
    });
    let mut a = Addon::load(&program, host)?;
    let language = std::env::var("LANG").unwrap_or_default().split(['.', '@']).next().unwrap_or("en").to_string();
    let mut event = Event::Start { language };
    loop {
        let v = a.send(&event)?;
        say(&json!({ "addon": m.name, "view": v }));
        // Once a second is the fastest. Nobody reads faster, and each time wakes the PC.
        event = match v.next {
            0 => match told.recv() {
                Ok(e) => e,
                Err(_) => return Ok(()),
            },
            n => match told.recv_timeout(Duration::from_secs(n.min(86_400))) {
                Ok(e) => e,
                Err(RecvTimeoutError::Timeout) => Event::Tick,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
        };
    }
}

fn main() {
    let set: Addons = iterum_components::load().get();
    let mut all: HashMap<String, Sender<Event>> = HashMap::new();
    for m in manifest::all(&manifest::folders()).into_iter().filter(|m| set.is_on(&m.name)) {
        // Only what it asks for and the user allowed. One without the other counts for nothing.
        let rights: Vec<Right> = m.wants.iter().filter(|r| set.allows(&m.name, r.words())).cloned().collect();
        let (tell, told) = channel();
        all.insert(m.name.clone(), tell);
        std::thread::Builder::new()
            .name(m.name.chars().take(15).collect())
            .spawn(move || {
                if let Err(e) = run(&m, rights, &told) {
                    say(&json!({ "addon": m.name, "ended": e, "title": m.title }));
                }
            })
            .expect("the kernel gives a thread");
    }
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if let (Some(to), Some(id)) = (v["addon"].as_str().and_then(|n| all.get(n)), v["click"].as_str()) {
            let _ = to.send(Event::Click(id.into()));
        }
    }
}
