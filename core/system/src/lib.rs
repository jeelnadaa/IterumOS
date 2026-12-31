// SPDX-License-Identifier: GPL-3.0-or-later
//! What runs on this PC and how busy it is. Task Manager and `iterumctl` both use this.
//!
//! * `admin` passes the administrator's password on to polkit.
//! * [`move_in`] brings files and bookmarks from the system used before.
//! * [`own_look`] starts programs that have a look of their own.
//! * [`drives`] lists drives and sticks, connects them and lets go of them.
//! * [`load`] reads processes, processor, memory, disks and network from the kernel.
//! * [`printers`] lists printers and what waits for them.
//! * [`standard`] chooses which program opens web pages, music and so on.
//! * [`startup`] lists and switches what starts by itself.
//! * [`weather`] asks for the weather at a place, once the user has named one.
//! * [`sound`] lists speakers and microphones, and says which program uses which.

#[cfg(unix)]
pub mod admin;
pub mod drives;
pub mod load;
pub mod move_in;
pub mod own_look;
pub mod printers;
pub mod sound;
pub mod standard;
pub mod startup;
pub mod weather;
