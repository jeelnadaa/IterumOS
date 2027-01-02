// SPDX-License-Identifier: GPL-3.0-or-later
//! One thing that Kuroko can do. Known words and models both end here, so both get the same rights and the same rules.

use serde::{Deserialize, Serialize};

/// Written the same way for a model, for scripts and in the list of what was done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum Step {
    /// Anything a shortcut can do, by its name in `iterumctl actions`.
    Do {
        action: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        to: String,
        /// A program to open.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        app: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<u64>,
    },
    /// A setting, such as `taskbar.position` and `top`.
    Set {
        setting: String,
        value: String,
    },
    /// More or less of a setting that is a number, in steps of its own.
    Change {
        setting: String,
        by: f64,
    },
    /// Takes back the last change of a setting.
    Undo,
    /// From 0 to 100.
    Volume {
        percent: u32,
    },
    Brightness {
        percent: u32,
    },
    /// Types into the field that has the keyboard.
    Type {
        text: String,
    },
    /// Presses keys, such as `Ctrl+S`.
    Press {
        keys: String,
    },
    /// Presses something on the screen by its name, as a screen reader would.
    Click {
        name: String,
        #[serde(default)]
        window: Option<u64>,
    },
    /// Says something after so many seconds.
    Timer {
        seconds: u64,
        name: String,
    },
    /// Opens a page.
    Web {
        address: String,
    },
    /// An answer, in words.
    Say {
        text: String,
    },
}

impl Step {
    /// In one line, for a list. The words are those of the command, as they stand in the files.
    pub fn in_short(&self) -> String {
        let with = |a: &str, b: &str| if b.is_empty() { a.to_string() } else { format!("{a} {b}") };
        match self {
            Self::Do { action, app, .. } if !app.is_empty() => with(action, app),
            Self::Do { action, to, .. } => with(action, to),
            Self::Set { setting, value } => format!("{setting} = {value}"),
            Self::Change { setting, by } => format!("{setting} {by:+}"),
            Self::Undo => "undo".into(),
            Self::Volume { percent } => format!("volume {percent} %"),
            Self::Brightness { percent } => format!("brightness {percent} %"),
            Self::Type { text } => with("type", text),
            Self::Press { keys } => with("keys", keys),
            Self::Click { name, .. } => with("press", name),
            Self::Timer { seconds, name } => with(&format!("timer {seconds} s"), name),
            Self::Web { address } => with("open", address),
            Self::Say { text } => with("say", text),
        }
    }

    pub fn action(name: &str) -> Self {
        Self::to(name, "")
    }

    pub fn to(name: &str, to: &str) -> Self {
        Self::Do { action: name.into(), to: to.into(), app: String::new(), window: None }
    }

    pub fn open(app: &str) -> Self {
        Self::Do { action: "open".into(), to: String::new(), app: app.into(), window: None }
    }

    pub fn set(setting: &str, value: &str) -> Self {
        Self::Set { setting: setting.into(), value: value.into() }
    }

    pub fn more(setting: &str, by: f64) -> Self {
        Self::Change { setting: setting.into(), by }
    }
}
