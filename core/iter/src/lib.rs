// SPDX-License-Identifier: GPL-3.0-or-later
//! What `iter` and the Store do. Both use this, so both can do the same.
//!
//! * [`packages`] installs, removes and finds programs.
//! * [`catalog`] knows the names, pictures and descriptions of programs.
//! * [`snapshots`] keeps older states of the system and goes back to them.
//! * [`boot`] writes the start menu of the PC, and notices failed starts.
//! * [`update`] gets a newer, tested state.
//! * [`splash`] puts the user's boot animation in place.
//! * [`people`] adds and removes who can use this PC.
//! * [`limits`] is what a child may use, and how long. [`guest`] is for who only comes once.
//! * [`firewall`] keeps the PC closed to others, and opens single doors.
//! * [`share`] lets other PCs use folders and printers of this one.
//! * [`clean`] throws away what nobody needs any more.
//! * [`drivers`] knows what is built into the PC, and installs a better driver.
//! * [`secure`] signs what the PC starts from, for Secure Boot.
//! * [`firmware`] renews the firmware of the PC and its devices.
//! * [`proxy`] is the server everything to the internet goes through, where there has to be one.
//! * [`language`] changes the language of the system.
//! * [`camera`] switches all cameras off or on.
//! * [`custom`] changes a package and keeps the change through updates.

pub mod boot;
pub mod camera;
pub mod catalog;
pub mod clean;
pub mod custom;
pub mod drivers;
pub mod firewall;
pub mod firmware;
pub mod guest;
pub mod language;
pub mod limits;
pub mod packages;
pub mod people;
pub mod proxy;
pub mod read_ahead;
pub mod secure;
pub mod share;
pub mod snapshots;
pub mod splash;
pub mod start_over;
pub mod system;
pub mod update;
pub mod usb;
