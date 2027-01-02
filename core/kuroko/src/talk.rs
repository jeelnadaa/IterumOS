// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said between Kuroko and everybody who uses it: the panel of the desktop, `iterumctl kuroko`, and scripts. One
//! line of JSON each, over a socket in the folder of the session.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::draw::{Area, Drawing};
use crate::guard::Why;
use crate::step::Step;

/// Where Kuroko listens. Only the user can reach it.
pub fn socket() -> PathBuf {
    let run = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    run.join("iterum.kuroko.sock")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    /// A sentence, typed or heard.
    Say(String),
    /// The same, but in the background: on a hidden desktop, with hands of its own, while the person goes on working.
    SayBehind(String),
    /// Steps as they are, such as those of a recorded task.
    Steps(Vec<Step>),
    /// The answer to a question, by its number.
    Answer {
        question: u64,
        yes: bool,
    },
    /// Nothing moves any more.
    Stop,
    /// It listens: with `hold` until `Hush`, as long as a key is held, and otherwise until somebody makes a pause. Ends
    /// everything it does and says.
    Listen {
        #[serde(default)]
        hold: bool,
    },
    Hush,
    /// The key was let go at once: it was a tap, and it listens until somebody makes a pause.
    Tapped,
    /// Whether it may wait for its name now. It does if the settings say so, and never while the screen is locked.
    Waits(bool),
    /// Reads something out. Who shows its words has them in the right language.
    Speak(String),
    /// What it does now, and everything from now on.
    Follow,
    State,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mood {
    #[default]
    Idle,
    Listening,
    Thinking,
    Working,
    /// It waits for an answer.
    Asking,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    Mood(Mood),
    /// What was heard so far, and whether that is all of it.
    Heard {
        text: String,
        done: bool,
    },
    /// A step begins.
    Begins(Step),
    /// It is done, with an answer if there is one.
    Done {
        step: Step,
        answer: String,
    },
    /// It wasn't done, and why.
    Failed {
        step: Step,
        why: String,
    },
    Question {
        number: u64,
        step: Step,
        why: Why,
    },
    /// Words for the person.
    Says(String),
    /// It is about to use something there. Only for the eyes.
    Goes {
        window: u64,
        x: f64,
        y: f64,
    },
    /// Draws something, or moves what has this number already.
    Draws(Drawing),
    /// Numbers on everything that can be pressed, from 1 on.
    Numbers {
        window: u64,
        areas: Vec<Area>,
    },
    /// Everything that was drawn goes away.
    Wiped,
    /// The same about something that is done in the background. Questions come as they are.
    Behind(Box<Event>),
    /// The time of a timer is up. What it was for.
    Rings(String),
    /// Everything of what was asked for is done, or stopped.
    Finished {
        stopped: bool,
    },
    Error(String),
    Ok,
}
