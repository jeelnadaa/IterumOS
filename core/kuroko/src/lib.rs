// SPDX-License-Identifier: GPL-3.0-or-later
//! Kuroko, the assistant (SPEC section 14).
//!
//! * [`step`] is everything it can do, one thing at a time.
//! * [`words`] understands everyday sentences without any model, in English, German and Spanish.
//! * [`guard`] decides what it may do, what it has to ask for, and what it never does. No model has a say in that.

pub mod guard;
pub mod pattern;
pub mod step;
pub mod words;
