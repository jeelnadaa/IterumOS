// SPDX-License-Identifier: GPL-3.0-or-later
//! The clipboard: remembers what was copied, and keeps it when its program closes.
//!
//! GTK can only use the clipboard while one of its windows has the keyboard, so
//! this talks to the compositor directly. Reading waits for another program, so
//! it happens in a thread.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*};
use wl_clipboard_rs::{copy, paste};

/// The most things that are remembered, and the largest.
const REMEMBER: usize = 50;
const LARGEST: u64 = 30_000_000;

#[derive(Clone)]
pub enum Copied {
    Text(String),
    Picture(gdk::Texture, glib::Bytes),
}

#[derive(Default)]
pub struct Clip {
    pub all: RefCell<Vec<Copied>>,
    round: Cell<u32>,
    /// Waits for the clipboard to hold what was just put there.
    when_new: Cell<Option<Box<dyn FnOnce()>>>,
    /// What is in the clipboard now came from a password manager.
    secret: Cell<bool>,
}

/// Password managers mark what nobody should remember.
fn is_secret(types: &[String]) -> bool {
    types.iter().any(|t| t.to_lowercase().contains("passwordmanagerhint") || t.contains("password-manager-hint"))
}

/// The kind to ask for, out of what is offered.
fn best_kind(types: &[String]) -> Option<&'static str> {
    let has = |t: &str| types.iter().any(|x| x.eq_ignore_ascii_case(t));
    if has("text/plain;charset=utf-8") || has("text/plain") || has("UTF8_STRING") || has("STRING") {
        Some("text")
    } else if has("image/png") {
        Some("image/png")
    } else {
        None
    }
}

fn offer(bytes: Vec<u8>, kind: copy::MimeType) {
    // Making the offer waits for the compositor, and that must not hold up the shell.
    std::thread::spawn(move || {
        if let Err(e) = copy::Options::new().copy(copy::Source::Bytes(bytes.into()), kind) {
            eprintln!("Copying didn't work: {e}");
        }
    });
}

pub fn copy_text(text: &str) {
    offer(text.as_bytes().to_vec(), copy::MimeType::Text);
}

pub fn copy_picture(t: &gdk::Texture) {
    offer(t.save_to_png_bytes().to_vec(), copy::MimeType::Specific("image/png".into()));
}

/// The text that is in there now. It asks another program, so not on the main thread.
pub fn text() -> Option<String> {
    read("text/plain;charset=utf-8").and_then(|b| String::from_utf8(b).ok()).filter(|t| !t.is_empty())
}

fn read(kind: &str) -> Option<Vec<u8>> {
    let kind = if kind == "text" { paste::MimeType::Text } else { paste::MimeType::Specific(kind) };
    let (pipe, _) = paste::get_contents(paste::ClipboardType::Regular, paste::Seat::Unspecified, kind).ok()?;
    let mut data = Vec::new();
    pipe.take(LARGEST + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= LARGEST && !data.is_empty()).then_some(data)
}

impl Clip {
    /// Calls `f` once the clipboard holds something new. Ask before putting it there.
    pub fn once_new(&self, f: impl FnOnce() + 'static) {
        self.when_new.set(Some(Box::new(f)));
    }

    /// Something was copied that can be pasted as these kinds.
    pub fn changed(self: &Rc<Self>, types: &[String]) {
        if !types.is_empty()
            && let Some(f) = self.when_new.take()
        {
            f();
        }
        let round = self.round.get() + 1;
        self.round.set(round);
        if types.is_empty() {
            // The program closed. What it copied stays, unless it is secret.
            if !self.secret.get()
                && let Some(last) = self.all.borrow().first()
            {
                put(last);
            }
            return;
        }
        self.secret.set(is_secret(types));
        let Some(kind) = best_kind(types).filter(|_| !self.secret.get()) else { return };
        let me = self.clone();
        glib::spawn_future_local(async move {
            let Ok(Some(data)) = gio::spawn_blocking(move || read(kind)).await else { return };
            if me.round.get() == round {
                me.remember(kind, data);
            }
        });
    }

    fn remember(&self, kind: &str, data: Vec<u8>) {
        let new = if kind == "text" {
            let text = String::from_utf8_lossy(&data).into_owned();
            if text.trim().is_empty() {
                return;
            }
            Copied::Text(text)
        } else {
            let bytes = glib::Bytes::from_owned(data);
            let Ok(t) = gdk::Texture::from_bytes(&bytes) else { return };
            Copied::Picture(t, bytes)
        };
        let mut all = self.all.borrow_mut();
        all.retain(|o| match (o, &new) {
            (Copied::Text(a), Copied::Text(b)) => a != b,
            (Copied::Picture(_, a), Copied::Picture(_, b)) => a != b,
            _ => true,
        });
        all.insert(0, new);
        all.truncate(REMEMBER);
    }
}

/// Puts something remembered back into the clipboard.
pub fn put(c: &Copied) {
    match c {
        Copied::Text(t) => copy_text(t),
        Copied::Picture(_, png) => offer(png.to_vec(), copy::MimeType::Specific("image/png".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_and_unknown_kinds_are_left_alone() {
        let l = |t: &[&str]| t.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert!(is_secret(&l(&["text/plain", "x-kde-passwordManagerHint"])));
        assert!(!is_secret(&l(&["text/plain", "text/html"])));
        assert_eq!(best_kind(&l(&["text/html", "text/plain;charset=utf-8", "image/png"])), Some("text"));
        assert_eq!(best_kind(&l(&["image/bmp", "image/png"])), Some("image/png"));
        assert_eq!(best_kind(&l(&["application/x-thing"])), None);
    }

    #[test]
    fn the_same_text_is_kept_once_and_old_things_go() {
        let c = Clip::default();
        for i in 0..80 {
            c.remember("text", format!("{i}").into_bytes());
        }
        c.remember("text", b"70".to_vec());
        c.remember("text", b"  ".to_vec());
        let all = c.all.borrow();
        assert_eq!(all.len(), REMEMBER);
        assert!(matches!(&all[0], Copied::Text(t) if t == "70"));
        assert_eq!(all.iter().filter(|c| matches!(c, Copied::Text(t) if t == "70")).count(), 1);
    }
}
