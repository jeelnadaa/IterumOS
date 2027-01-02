// SPDX-License-Identifier: GPL-3.0-or-later
//! One thing that Kuroko can do. Known words and models both end here, so both get the same rights and the same rules.

use serde::{Deserialize, Serialize};

use crate::draw::{Area, Shape};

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
    /// Writes into a field by its name, in the place of what is there. Without text it is emptied.
    Fill {
        name: String,
        #[serde(default)]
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
    /// Draws on top of a window. What it is about is named, or told by its place.
    Show {
        #[serde(default)]
        shape: Shape,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        area: Option<Area>,
        /// Where an arrow comes from, or the points of a line.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<(f64, f64)>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        color: String,
    },
    /// Takes away everything that was drawn.
    Wipe,
    /// Puts a number on everything that can be pressed.
    Numbers,
    /// Clicks at a place, in a program that says nothing about itself. 1 is the left button, 2 the middle and 3 the right one.
    ClickAt {
        x: f64,
        y: f64,
        #[serde(default = "first")]
        button: u8,
        #[serde(default = "first")]
        times: u8,
    },
    /// Holds the button down from one place to another.
    Drag {
        x: f64,
        y: f64,
        to_x: f64,
        to_y: f64,
    },
    /// Turns the wheel over a thing, or in the middle of the window. Down is positive.
    Scroll {
        down: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
    },
    /// Uses a tool of another program (MCP). `input` is JSON.
    Tool {
        service: String,
        tool: String,
        #[serde(default)]
        input: String,
    },
    /// An answer, in words.
    Say {
        text: String,
    },
}

fn first() -> u8 {
    1
}

impl Step {
    /// Whether it only shows or says something, and changes nothing.
    pub fn only_shows(&self) -> bool {
        matches!(self, Self::Show { .. } | Self::Wipe | Self::Numbers | Self::Say { .. } | Self::Timer { .. })
    }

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
            Self::Fill { name, text } => format!("fill {name}: {text}"),
            Self::Press { keys } => with("keys", keys),
            Self::Click { name, .. } => with("press", name),
            Self::Timer { seconds, name } => with(&format!("timer {seconds} s"), name),
            Self::Web { address } => with("open", address),
            Self::Say { text } => with("say", text),
            Self::Show { name, text, .. } => with("show", if name.is_empty() { text } else { name }),
            Self::Tool { service, tool, input } => with(&format!("{service}: {tool}"), if input == "{}" { "" } else { input }),
            Self::Wipe => "wipe".into(),
            Self::Numbers => "numbers".into(),
            Self::ClickAt { x, y, .. } => format!("click at {x:.0}, {y:.0}"),
            Self::Drag { x, y, to_x, to_y } => format!("drag {x:.0}, {y:.0} to {to_x:.0}, {to_y:.0}"),
            Self::Scroll { down, name } => with(&format!("scroll {down}"), name),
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
