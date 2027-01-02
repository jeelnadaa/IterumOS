// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads answers out, with the voice of this PC (espeak-ng). Nothing is sent for it.

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Voice(Arc<Mutex<Option<Child>>>);

impl Voice {
    /// Says it, and stops what was being said before.
    pub fn say(&self, text: &str, language: &str) {
        self.hush();
        // Signs are read by their names otherwise: "asterisk asterisk".
        let text: String = text.chars().map(|c| if c.is_alphanumeric() || ".,;:!?'-%°€$ ".contains(c) { c } else { ' ' }).collect();
        // After "--" nothing is taken for an option, whatever a model writes.
        let program = std::env::var("ITERUM_SPEAKER").unwrap_or_else(|_| "espeak-ng".into());
        let c = Command::new(program)
            .args(["-v", language, "-s", "165", "--", text.trim()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match c {
            Ok(c) => *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(c),
            Err(e) => eprintln!("espeak-ng: {e}"),
        }
    }

    pub fn hush(&self) {
        if let Some(mut c) = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
