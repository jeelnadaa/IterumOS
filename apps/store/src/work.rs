// SPDX-License-Identifier: GPL-3.0-or-later
//! Installs, removes and updates, one after the other. Each step is a command of `iter`, started with
//! the administrator's rights. polkit asks for the password in the window of the shell.

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk::{gio, glib};
use iter::packages;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Install(String),
    Remove(String),
    Update,
    /// Asks the servers what is new.
    Check,
}

impl Job {
    fn words(&self) -> Vec<&str> {
        match self {
            Self::Install(n) => vec!["--yes", "install", n],
            Self::Remove(n) => vec!["--yes", "remove", n],
            Self::Update => vec!["--yes", "update"],
            Self::Check => vec!["check"],
        }
    }
}

/// How a job ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Fine,
    /// The user closed the question for the password.
    Refused,
    Failed(String),
}

type Listener = Rc<dyn Fn(&Job, Option<&End>)>;

#[derive(Default)]
pub struct Work {
    /// Everything on this PC, by the name it is installed with.
    present: RefCell<HashSet<String>>,
    waiting: RefCell<VecDeque<Job>>,
    now: RefCell<Option<Job>>,
    listeners: RefCell<Vec<Listener>>,
    looked: Cell<bool>,
}

impl Work {
    pub fn has(&self, name: &str) -> bool {
        self.present.borrow().contains(name)
    }

    /// Whether something is about to happen with this program.
    pub fn busy(&self, name: &str) -> bool {
        let of = |j: &Job| matches!(j, Job::Install(n) | Job::Remove(n) if n == name);
        self.now.borrow().as_ref().is_some_and(of) || self.waiting.borrow().iter().any(of)
    }

    pub fn doing(&self, job: &Job) -> bool {
        self.now.borrow().as_ref() == Some(job) || self.waiting.borrow().contains(job)
    }

    pub fn listen(&self, f: impl Fn(&Job, Option<&End>) + 'static) {
        self.listeners.borrow_mut().push(Rc::new(f));
    }

    /// Learns what is installed, then calls `then`.
    pub fn look(self: &Rc<Self>, then: impl FnOnce() + 'static) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(all) = gio::spawn_blocking(packages::present).await {
                me.present.replace(all);
                me.looked.set(true);
            }
            then();
        });
    }

    pub fn add(self: &Rc<Self>, job: Job) {
        if self.doing(&job) {
            return;
        }
        self.waiting.borrow_mut().push_back(job.clone());
        self.tell(&job, None);
        self.next();
    }

    fn tell(&self, job: &Job, end: Option<&End>) {
        let all: Vec<Listener> = self.listeners.borrow().clone();
        for f in all {
            f(job, end);
        }
    }

    fn next(self: &Rc<Self>) {
        if self.now.borrow().is_some() {
            return;
        }
        let Some(job) = self.waiting.borrow_mut().pop_front() else { return };
        self.now.replace(Some(job.clone()));
        let me = self.clone();
        glib::spawn_future_local(async move {
            let j = job.clone();
            let end = gio::spawn_blocking(move || run(&j)).await.unwrap_or_else(|_| End::Failed(String::new()));
            if let Ok(all) = gio::spawn_blocking(packages::present).await {
                me.present.replace(all);
            }
            me.now.replace(None);
            me.tell(&job, Some(&end));
            me.next();
        });
    }
}

fn run(job: &Job) -> End {
    let out = Command::new("pkexec").arg("/usr/bin/iter").args(job.words()).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).output();
    match out {
        Err(e) => End::Failed(e.to_string()),
        Ok(o) => ended(o.status.code(), &String::from_utf8_lossy(&o.stderr)),
    }
}

fn ended(code: Option<i32>, errors: &str) -> End {
    match code {
        Some(0) => End::Fine,
        // Of pkexec: the question was closed, or nobody may say yes.
        Some(126) => End::Refused,
        _ => {
            // The last lines say it best. The ones before are about each step.
            let mut last: Vec<&str> = errors.lines().map(str::trim).filter(|l| !l.is_empty()).rev().take(4).collect();
            last.reverse();
            End::Failed(last.join("\n"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_are_commands_anyone_can_type() {
        assert_eq!(Job::Install("gimp".into()).words(), ["--yes", "install", "gimp"]);
        assert_eq!(Job::Remove("org.gimp.GIMP".into()).words(), ["--yes", "remove", "org.gimp.GIMP"]);
        assert_eq!((Job::Update.words(), Job::Check.words()), (vec!["--yes", "update"], vec!["check"]));
    }

    #[test]
    fn closing_the_question_is_not_an_error() {
        assert_eq!(ended(Some(0), "warning: x"), End::Fine);
        assert_eq!(ended(Some(126), "Error executing command as another user"), End::Refused);
        assert_eq!(ended(Some(1), "a\n\nb\nc\nd\ne\n"), End::Failed("b\nc\nd\ne".into()));
        assert_eq!(ended(None, ""), End::Failed(String::new()));
    }
}
