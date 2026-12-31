// SPDX-License-Identifier: MIT OR Apache-2.0
//! Make add-ons for IterumOS.
//!
//! An add-on gets events and answers with what it shows. This one counts clicks:
//!
//! ```ignore
//! use iterum_kit::{Addon, Event, View, addon};
//!
//! #[derive(Default)]
//! struct Counter(u32);
//!
//! impl Addon for Counter {
//!     fn event(&mut self, e: Event) -> View {
//!         if let Event::Click(_) = e {
//!             self.0 += 1;
//!         }
//!         View::text(format!("{} clicks", self.0))
//!     }
//! }
//!
//! addon!(Counter);
//! ```
//!
//! Everything outside itself it has to ask for, with the functions below. What isn't in its `addon.kdl`, or what
//! the user didn't allow, answers with an error, and the add-on goes on.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// It was switched on. Always the first.
    Start { language: String },
    /// The time in [`View::next`] is over.
    Tick,
    /// Something in its menu was chosen. Empty for its sign on the bar, when it has no menu.
    Click(String),
}

/// What it shows on the bar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct View {
    /// The name of an icon, such as `starred-symbolic`.
    pub icon: String,
    pub text: String,
    /// Read by screen readers, and shown when the pointer rests on it.
    pub tip: String,
    pub menu: Vec<Item>,
    /// Seconds until the next [`Event::Tick`]. 0 for none.
    pub next: u64,
}

/// A line in the menu. Without an `id` it can't be chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: String,
    pub icon: String,
    pub text: String,
    pub about: String,
    /// Shows a mark in front of it.
    pub on: bool,
}

impl View {
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// Asks to be called again after so many seconds. The longer, the less battery it needs.
    pub fn again_in(mut self, seconds: u64) -> Self {
        self.next = seconds;
        self
    }
}

impl Item {
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self { id: id.into(), text: text.into(), ..Self::default() }
    }
}

pub trait Addon: Default + 'static {
    fn event(&mut self, e: Event) -> View;
}

type Answer<T = ()> = Result<T, String>;

fn ask(question: &Value) -> Answer<Value> {
    #[derive(Deserialize)]
    struct Said {
        #[serde(default)]
        ok: Value,
        no: Option<String>,
    }
    let said: Said = serde_json::from_str(&outside::ask(&question.to_string())).map_err(|e| e.to_string())?;
    said.no.map_or(Ok(said.ok), Err)
}

fn text(v: Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// The time now, in a format like `%H:%M`. `zone` is a place such as `Asia/Tokyo`, or empty for here.
pub fn time(format: &str, zone: &str) -> Answer<String> {
    ask(&json!({ "time": { "format": format, "zone": zone } })).map(text)
}

/// What [`keep`] put away, also in an earlier session.
pub fn kept(key: &str) -> Option<String> {
    ask(&json!({ "kept": { "key": key } })).ok()?.as_str().map(String::from)
}

/// Keeps a text for the next time. 64 KB in all.
pub fn keep(key: &str, value: &str) -> Answer {
    ask(&json!({ "keep": { "key": key, "value": value } })).map(drop)
}

/// Gets a page over `https`. Wants `"network" "the.server"`.
pub fn fetch(url: &str) -> Answer<String> {
    ask(&json!({ "fetch": { "url": url } })).map(text)
}

/// Reads a file such as `~/Music/list.txt`. Wants `"files" "~/Music"`.
pub fn read(path: &str) -> Answer<String> {
    ask(&json!({ "read": { "path": path } })).map(text)
}

/// The names in a folder, and whether each is a folder. Wants `"files"`.
pub fn list(path: &str) -> Answer<Vec<(String, bool)>> {
    let v = ask(&json!({ "list": { "path": path } }))?;
    Ok(v.as_array().into_iter().flatten().map(|f| (text(f["name"].clone()), f["folder"] == true)).collect())
}

/// Writes a file. Wants `"change" "~/Folder"`.
pub fn write(path: &str, content: &str) -> Answer {
    ask(&json!({ "write": { "path": path, "text": content } })).map(drop)
}

/// Deletes a file. Wants `"change" "~/Folder"`.
pub fn delete(path: &str) -> Answer {
    ask(&json!({ "delete": { "path": path } })).map(drop)
}

/// Runs a program to its end and gives back what it wrote. Wants `"run" "program"`.
pub fn run(program: &str, args: &[&str]) -> Answer<String> {
    ask(&json!({ "run": { "program": program, "args": args } })).map(text)
}

/// Wants `"clipboard"`.
pub fn copy(what: &str) -> Answer {
    ask(&json!({ "copy": { "text": what } })).map(drop)
}

/// Wants `"clipboard"`.
pub fn paste() -> Answer<String> {
    ask(&json!({ "paste": {} })).map(text)
}

/// Shows a message, at most every ten seconds. Wants `"notifications"`.
pub fn tell(title: &str, content: &str) -> Answer {
    ask(&json!({ "tell": { "title": title, "text": content } })).map(drop)
}

/// The border between the add-on and the desktop.
///
/// This is the only place with `unsafe`. WebAssembly has no other way to call a function of its host, or to read
/// what the host wrote into its memory. Every place and length used here comes from `iterum_alloc` below, and a
/// mistake could only harm the add-on itself, because the host checks each one.
#[doc(hidden)]
#[allow(unsafe_code)]
pub mod outside {
    use std::cell::RefCell;

    thread_local! {
        /// The memory given to the host, until it was read.
        static GIVEN: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
        /// The last answer. The host reads it after the function has returned.
        static ANSWER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    #[cfg(target_arch = "wasm32")]
    #[link(wasm_import_module = "iterum")]
    unsafe extern "C" {
        #[link_name = "ask"]
        fn host_ask(at: u32, length: u32) -> u64;
    }

    pub fn alloc(length: u32) -> u32 {
        let v = vec![0u8; length as usize];
        let at = v.as_ptr() as usize as u32;
        GIVEN.with_borrow_mut(|g| g.push(v));
        at
    }

    /// Takes back what the host wrote into.
    pub fn take(at: u32, length: u32) -> String {
        let v = GIVEN.with_borrow_mut(|g| g.iter().position(|v| v.as_ptr() as usize as u32 == at).map(|i| g.swap_remove(i)));
        v.map(|v| String::from_utf8_lossy(&v[..(length as usize).min(v.len())]).into_owned()).unwrap_or_default()
    }

    pub fn answer(text: String) -> u64 {
        ANSWER.with_borrow_mut(|a| {
            *a = text.into_bytes();
            u64::from(a.as_ptr() as usize as u32) << 32 | a.len() as u64
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn ask(question: &str) -> String {
        // The text stays where it is during the call.
        let at = unsafe { host_ask(question.as_ptr() as usize as u32, question.len() as u32) };
        take((at >> 32) as u32, at as u32)
    }

    /// Outside of the desktop there is nobody to ask. For tests of the add-on itself.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ask(_: &str) -> String {
        r#"{"no":"not in the desktop"}"#.into()
    }
}

#[doc(hidden)]
pub fn event<A: Addon>(a: &mut Option<A>, at: u32, length: u32) -> u64 {
    let e = serde_json::from_str(&outside::take(at, length)).unwrap_or(Event::Tick);
    let v = a.get_or_insert_with(A::default).event(e);
    outside::answer(serde_json::to_string(&v).unwrap_or_default())
}

/// Makes a type the add-on of this file.
#[macro_export]
macro_rules! addon {
    ($t:ty) => {
        thread_local! {
            static ADDON: std::cell::RefCell<Option<$t>> = const { std::cell::RefCell::new(None) };
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn iterum_alloc(length: u32) -> u32 {
            $crate::outside::alloc(length)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn iterum_event(at: u32, length: u32) -> u64 {
            ADDON.with_borrow_mut(|a| $crate::event(a, at, length))
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_read() {
        let e = |t: &str| serde_json::from_str::<Event>(t).unwrap();
        assert_eq!(e(r#"{"start":{"language":"de_DE"}}"#), Event::Start { language: "de_DE".into() });
        assert_eq!((e("\"tick\""), e(r#"{"click":"a"}"#)), (Event::Tick, Event::Click("a".into())));
    }

    #[test]
    fn outside_of_the_desktop_everything_is_refused() {
        assert!(fetch("https://example.org").is_err() && kept("x").is_none());
    }
}
