// SPDX-License-Identifier: GPL-3.0-or-later
//! Add-ons: small programs from anyone, which can do nothing but what the user allowed (SPEC section 5.6).
//!
//! * [`manifest`] reads what an add-on is and what it wants.
//! * [`sandbox`] runs one, with limits for time and memory.
//! * [`manage`] switches them on and off.
//! * [`host`] does what it asks for, after looking whether it may.

pub mod host;
pub mod manage;
pub mod manifest;
pub mod sandbox;

pub use host::Host;
pub use manifest::{Manifest, Right};
pub use sandbox::{Addon, Event, Item, View};
