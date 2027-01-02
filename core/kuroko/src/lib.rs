// SPDX-License-Identifier: GPL-3.0-or-later
//! Kuroko, the assistant (SPEC section 14).
//!
//! * [`step`] is everything it can do, one thing at a time.
//! * [`words`] understands everyday sentences without any model, in English, German and Spanish.
//! * [`brain`] lets a model work on a task, step by step, within what the person asked for.
//! * [`costs`] and [`log`] are what it used and what it did, for looking back.
//! * [`draw`] is what it draws on top of the screen.
//! * [`engine`] carries steps out, asks where it has to, and stops at once.
//! * [`talk`] is what it says to the desktop, to commands and to scripts.
//! * [`scope`] is what a task may touch, decided before a model has read anything.
//! * [`model`] talks to language models, on this PC or in the cloud.
//! * [`oauth`] signs in to services in the browser.
//! * [`guard`] decides what it may do, what it has to ask for, and what it never does. No model has a say in that.

#[cfg(feature = "models")]
pub mod brain;
pub mod costs;
pub mod draw;
pub mod engine;
pub mod guard;
pub mod log;
#[cfg(feature = "models")]
pub mod model;
#[cfg(feature = "models")]
pub mod oauth;
pub mod pattern;
pub mod scope;
pub mod step;
pub mod talk;
pub mod words;
